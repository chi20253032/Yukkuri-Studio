package studio.yukkuri.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.gestures.animateScrollBy
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.Send
import androidx.compose.material.icons.filled.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.key.*
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import studio.yukkuri.data.*

@Composable
fun <T> EnumDropdown(label: String, value: T, options: List<T>, text: (T) -> String, onChange: (T) -> Unit, modifier: Modifier = Modifier) {
    var open by remember { mutableStateOf(false) }
    Box(modifier) {
        OutlinedButton(onClick = { open = true }, modifier = Modifier.fillMaxWidth()) {
            Text("$label: ${text(value)}", Modifier.weight(1f))
            Icon(Icons.Filled.ArrowDropDown, null)
        }
        DropdownMenu(open, onDismissRequest = { open = false }) {
            options.forEach { o ->
                DropdownMenuItem(text = { Text(text(o)) }, onClick = {
                    onChange(o)
                    open = false
                })
            }
        }
    }
}

@Composable
fun LabeledSlider(label: String, value: Float, range: ClosedFloatingPointRange<Float>, format: (Float) -> String = { it.toInt().toString() }, onChange: (Float) -> Unit) {
    Column {
        Row {
            Text(label, style = MaterialTheme.typography.labelMedium, modifier = Modifier.weight(1f))
            Text(format(value), style = MaterialTheme.typography.labelMedium)
        }
        Slider(value = value, onValueChange = onChange, valueRange = range)
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class, ExperimentalLayoutApi::class)
@Composable
fun Inspector(state: AppState, modifier: Modifier) {
    val p = state.project ?: return
    val item = p.items.firstOrNull { it.id == state.selected }
    Surface(modifier.padding(end = 12.dp, top = 12.dp, bottom = 12.dp), shape = RoundedCornerShape(24.dp), color = MaterialTheme.colorScheme.surfaceContainerLow) {
        Column(Modifier.padding(16.dp).verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            Text("プロパティ", style = MaterialTheme.typography.titleMediumEmphasized)
            if (item == null) {
                Text("タイムラインのアイテムを選択すると、ここで編集できます。", color = MaterialTheme.colorScheme.onSurfaceVariant)
                HorizontalDivider()
                OutlinedButton(onClick = { state.autoExpressions(overwrite = false) }, modifier = Modifier.fillMaxWidth()) {
                    Icon(Icons.Filled.EmojiEmotions, null); Spacer(Modifier.width(6.dp)); Text("セリフに表情を自動で付ける")
                }
                Text("ショートカット（F1 で一覧）", style = MaterialTheme.typography.titleSmall)
                listOf(
                    "Enter" to "セリフ追加", "Tab" to "話者切替", "Space" to "再生 / 停止", "S" to "再生位置で分割",
                    "Ctrl+K" to "コマンドを探す", "Ctrl+C / V" to "コピー / 貼り付け", "Shift+Delete" to "詰めて削除", "Alt+ドラッグ" to "スナップ無効",
                ).forEach { (k, v) ->
                    Row { Text(k, style = MaterialTheme.typography.labelMedium, modifier = Modifier.width(130.dp)); Text(v, style = MaterialTheme.typography.bodySmall) }
                }
                return@Column
            }
            val many = state.selectedIds().size
            if (many > 1) {
                Text("$many 件を選択中", style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.primary)
                Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    OutlinedButton(onClick = { state.autoExpressions(overwrite = true) }) { Text("表情を自動") }
                    OutlinedButton(onClick = { state.showAiRewrite = true }) { Text("AIで書き換え") }
                }
                Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    OutlinedButton(onClick = { state.copySelection() }) { Text("コピー") }
                    OutlinedButton(onClick = { state.rippleDelete() }) { Text("詰めて削除") }
                }
                HorizontalDivider()
            }
            key(item.id, item.start, item.duration, item.kind, item.keyframes, item.extra) { ItemEditor(state, p, item) }
            HorizontalDivider()
            OrganizeRow(state, p, many > 1)
        }
    }
}

@OptIn(ExperimentalLayoutApi::class, ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun ItemEditor(state: AppState, p: Project, item: Item) {
    var draft by remember { mutableStateOf(item) }
    val changed = draft != item
    when (val k = draft.kind) {
        is ItemKind.Line -> {
            EnumDropdown("話者", p.character(k.character), p.characters, { it?.name ?: "?" }, { c -> if (c != null) draft = draft.copy(kind = k.copy(character = c.id)) })
            Text("表情", style = MaterialTheme.typography.labelMedium)
            FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                Expression.entries.forEach { e ->
                    FilterChip(selected = k.expression == e, onClick = { draft = draft.copy(kind = k.copy(expression = e)) }, label = { Text(e.label) })
                }
            }
            OutlinedTextField(k.text, { draft = draft.copy(kind = k.copy(text = it)) }, label = { Text("セリフ") }, modifier = Modifier.fillMaxWidth(), minLines = 2)
            OutlinedTextField(k.reading ?: "", { draft = draft.copy(kind = k.copy(reading = it.ifBlank { null })) }, label = { Text("読み（空欄で自動）") }, modifier = Modifier.fillMaxWidth())
            var autoReading by remember(k.text) { mutableStateOf("") }
            LaunchedEffect(k.text) {
                autoReading = runCatching { state.core.call("reading", mapOf("text" to str(k.text)))["reading"].toString().trim('"') }.getOrDefault("")
            }
            Text("自動読み: $autoReading", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            val ch = p.character(k.character)
            LabeledSlider("話速", (k.speed ?: ch?.voice?.speed ?: 100).toFloat(), 50f..300f) { draft = draft.copy(kind = k.copy(speed = it.toInt())) }
            LabeledSlider("高さ", (k.pitch ?: ch?.voice?.pitch ?: 100).toFloat(), 50f..200f) { draft = draft.copy(kind = k.copy(pitch = it.toInt())) }
            LabeledSlider("音量", (k.volume ?: ch?.voice?.volume ?: 100).toFloat(), 0f..200f) { draft = draft.copy(kind = k.copy(volume = it.toInt())) }
            OutlinedTextField(
                k.emphasis.joinToString("、"),
                { draft = draft.copy(kind = k.copy(emphasis = it.split('、', ',').map(String::trim).filter(String::isNotEmpty))) },
                label = { Text("強調する語（、区切り）") },
                modifier = Modifier.fillMaxWidth(),
            )
            TextButton(onClick = { draft = draft.copy(kind = k.copy(speed = null, pitch = null, volume = null)) }) { Text("声をキャラクター既定に戻す") }
        }
        is ItemKind.Telop -> {
            OutlinedTextField(k.text, { draft = draft.copy(kind = k.copy(text = it)) }, label = { Text("テキスト") }, modifier = Modifier.fillMaxWidth(), minLines = 2)
            LabeledSlider("大きさ", k.style.size, 0.02f..0.25f, { "%.0f%%".replace("%.0f", (it * 100).toInt().toString()) }) { draft = draft.copy(kind = k.copy(style = k.style.copy(size = it))) }
            LabeledSlider("X 位置", k.style.x, 0f..1f, { (it * 100).toInt().toString() + "%" }) { draft = draft.copy(kind = k.copy(style = k.style.copy(x = it))) }
            LabeledSlider("Y 位置", k.style.y, 0f..1f, { (it * 100).toInt().toString() + "%" }) { draft = draft.copy(kind = k.copy(style = k.style.copy(y = it))) }
            ColorField("文字色", k.style.color) { draft = draft.copy(kind = k.copy(style = k.style.copy(color = it))) }
            ColorField("縁取り色", k.style.outline) { draft = draft.copy(kind = k.copy(style = k.style.copy(outline = it))) }
        }
        is ItemKind.Image -> {
            Text(k.path, style = MaterialTheme.typography.bodySmall)
            LabeledSlider("大きさ", k.scale, 0.05f..1.5f, { (it * 100).toInt().toString() + "%" }) { draft = draft.copy(kind = k.copy(scale = it)) }
            LabeledSlider("X 位置", k.x, 0f..1f, { (it * 100).toInt().toString() + "%" }) { draft = draft.copy(kind = k.copy(x = it)) }
            LabeledSlider("Y 位置", k.y, 0f..1f, { (it * 100).toInt().toString() + "%" }) { draft = draft.copy(kind = k.copy(y = it)) }
        }
        is ItemKind.Bgm -> {
            Text(k.path, style = MaterialTheme.typography.bodySmall)
            LabeledSlider("音量", k.volume, 0f..1.5f, { (it * 100).toInt().toString() + "%" }) { draft = draft.copy(kind = k.copy(volume = it)) }
        }
        is ItemKind.Se -> {
            Text(k.path, style = MaterialTheme.typography.bodySmall)
            LabeledSlider("音量", k.volume, 0f..2f, { (it * 100).toInt().toString() + "%" }) { draft = draft.copy(kind = k.copy(volume = it)) }
        }
        is ItemKind.Scene -> {
            OutlinedTextField(k.title, { draft = draft.copy(kind = k.copy(title = it)) }, label = { Text("シーン名（チャプター）") }, modifier = Modifier.fillMaxWidth())
            EnumDropdown("転換", k.transition, Anim.entries, { it.label }, { draft = draft.copy(kind = k.copy(transition = it)) })
        }
        is ItemKind.Video -> {
            Text(k.path, style = MaterialTheme.typography.bodySmall)
            LabeledSlider("大きさ", k.scale, 0.05f..1.5f, { (it * 100).toInt().toString() + "%" }) { draft = draft.copy(kind = k.copy(scale = it)) }
            LabeledSlider("X 位置", k.x, 0f..1f, { (it * 100).toInt().toString() + "%" }) { draft = draft.copy(kind = k.copy(x = it)) }
            LabeledSlider("Y 位置", k.y, 0f..1f, { (it * 100).toInt().toString() + "%" }) { draft = draft.copy(kind = k.copy(y = it)) }
            NumberField("動画の開始位置 (秒・トリミング)", k.trim) { draft = draft.copy(kind = k.copy(trim = it.coerceAtLeast(0.0))) }
            LabeledSlider("再生速度", k.speed, 0.25f..4f, { ((it * 100).toInt() / 100.0).toString() + "x" }) { draft = draft.copy(kind = k.copy(speed = it)) }
            LabeledSlider("音量", k.volume, 0f..2f, { (it * 100).toInt().toString() + "%" }) { draft = draft.copy(kind = k.copy(volume = it)) }
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                OutlinedButton(onClick = { draft = draft.copy(kind = k.copy(x = 0.5f, y = 0.5f, scale = 1f)) }) { Text("全画面") }
                OutlinedButton(onClick = { draft = draft.copy(kind = k.copy(x = 0.8f, y = 0.22f, scale = 0.3f)) }) { Text("ワイプ(右上)") }
            }
        }
        is ItemKind.Visibility -> {
            EnumDropdown("キャラクター", p.character(k.character), p.characters, { it?.name ?: "?" }, { c -> if (c != null) draft = draft.copy(kind = k.copy(character = c.id)) })
            Row(verticalAlignment = Alignment.CenterVertically) {
                Switch(k.visible, { draft = draft.copy(kind = k.copy(visible = it)) })
                Spacer(Modifier.width(8.dp))
                Text(if (k.visible) "ここから立ち絵を表示" else "ここから立ち絵を隠す（声と字幕はそのまま）")
            }
        }
        is ItemKind.Shape -> ShapeEditor(k) { draft = draft.copy(kind = it) }
        is ItemKind.Effect -> {
            EnumDropdown("エフェクト", k.effect, EffectKind.entries.toList(), { it.label }, { draft = draft.copy(kind = k.copy(effect = it)) })
            LabeledSlider("強さ", k.strength, 0f..1f, { (it * 100).toInt().toString() + "%" }) { draft = draft.copy(kind = k.copy(strength = it)) }
        }
        is ItemKind.Bg -> {
            when (val b = k.background) {
                is Background.Image -> Text(b.path, style = MaterialTheme.typography.bodySmall)
                is Background.Color -> ColorField("色", b.color) { draft = draft.copy(kind = ItemKind.Bg(Background.Color(it))) }
                is Background.Gradient -> {
                    ColorField("上", b.top) { draft = draft.copy(kind = ItemKind.Bg(b.copy(top = it))) }
                    ColorField("下", b.bottom) { draft = draft.copy(kind = ItemKind.Bg(b.copy(bottom = it))) }
                }
            }
        }
    }
    ExtraEditor(state, p, item, draft) { draft = it }
    HorizontalDivider()
    if (draft.kind !is ItemKind.Line) {
        NumberField("開始 (秒)", draft.start) { draft = draft.copy(start = it.coerceAtLeast(0.0)) }
        NumberField("長さ (秒)", draft.duration) { draft = draft.copy(duration = it.coerceAtLeast(0.05)) }
        if (draft.isVisual) {
            EnumDropdown("登場", draft.animIn, Anim.forItems, { it.label }, { draft = draft.copy(animIn = it) })
            EnumDropdown("退場", draft.animOut, Anim.forItems, { it.label }, { draft = draft.copy(animOut = it) })
        }
    } else {
        Text("開始 ${formatTime(item.start)} ・ 長さ ${formatTime(item.duration)}（音声に合わせて自動）", style = MaterialTheme.typography.bodySmall)
    }
    if (item.isVisual) KeyframeSection(state, item)
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Button(onClick = { state.updateItem(draft, synth = draft.kind is ItemKind.Line) }, enabled = changed, shapes = ButtonDefaults.shapes()) {
            Icon(Icons.Filled.Check, null)
            Spacer(Modifier.width(6.dp))
            Text("適用")
        }
        OutlinedButton(onClick = { state.deleteByMode() }) {
            Icon(Icons.Filled.Delete, null)
            Spacer(Modifier.width(6.dp))
            Text("削除")
        }
    }
}

@Composable
fun NumberField(label: String, value: Double, onChange: (Double) -> Unit) {
    var text by remember(value) { mutableStateOf(((value * 1000).toLong() / 1000.0).toString()) }
    OutlinedTextField(text, {
        text = it
        it.toDoubleOrNull()?.let(onChange)
    }, label = { Text(label) }, singleLine = true, modifier = Modifier.fillMaxWidth())
}

@Composable
fun ColorField(label: String, value: Rgba, onChange: (Rgba) -> Unit) {
    var text by remember(value) { mutableStateOf(value.hex()) }
    Row(verticalAlignment = Alignment.CenterVertically) {
        Box(Modifier.size(28.dp).background(androidx.compose.ui.graphics.Color(value.r, value.g, value.b), RoundedCornerShape(8.dp)))
        Spacer(Modifier.width(8.dp))
        OutlinedTextField(text, {
            text = it
            Rgba.parse(it)?.let(onChange)
        }, label = { Text(label) }, singleLine = true, modifier = Modifier.fillMaxWidth())
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class, ExperimentalLayoutApi::class)
@Composable
fun AiPanel(state: AppState, modifier: Modifier) {
    var input by remember { mutableStateOf("") }
    val list = rememberLazyListState()
    val cards = state.aiPendingScript != null && state.aiHunks.isNotEmpty()
    LaunchedEffect(cards, state.aiHunks) { if (cards) list.animateScrollToItem(state.aiChat.size) }
    LaunchedEffect(state.aiChat.size, state.aiThinking) { if (state.aiChat.isNotEmpty() && !cards) list.animateScrollBy(100_000f) }
    Surface(modifier.padding(end = 12.dp, top = 12.dp, bottom = 12.dp), shape = RoundedCornerShape(28.dp), color = MaterialTheme.colorScheme.surfaceContainerHigh) {
        Column(Modifier.padding(16.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Icon(Icons.Filled.AutoAwesome, null, tint = MaterialTheme.colorScheme.primary)
                Spacer(Modifier.width(8.dp))
                Text("AIと作る", style = MaterialTheme.typography.titleLargeEmphasized, modifier = Modifier.weight(1f))
                IconButton(onClick = { state.aiChat.clear(); state.clearPending() }) { Icon(Icons.Filled.DeleteSweep, "会話をクリア") }
            }
            // while changes are being looked at they get the room
            if (!cards) Text(
                "AI が台本を YKScript（コード）で書き、アプリが検証・描画します",
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                maxLines = 1,
            )
            if (!cards) Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                listOf("ai_direct" to "まるごと演出", "ai_opening" to "冒頭を3案", "ai_ending" to "オチを3案", "ai_review" to "レビュー").forEach { (id, label) ->
                    val c = editorCommands.first { it.id == id }
                    AssistChip(onClick = { c.action(state) }, enabled = !state.aiThinking, label = { Text(label) }, leadingIcon = { Icon(c.icon, null, Modifier.size(18.dp)) })
                }
            }
            Spacer(Modifier.height(8.dp))
            Surface(Modifier.weight(1f).fillMaxWidth(), shape = RoundedCornerShape(20.dp), color = MaterialTheme.colorScheme.surface, border = androidx.compose.foundation.BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant)) {
            LazyColumn(Modifier.fillMaxSize(), state = list, verticalArrangement = Arrangement.spacedBy(8.dp), contentPadding = PaddingValues(10.dp)) {
                if (state.aiChat.isEmpty() && !cards) {
                    item {
                        Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                            listOf(
                                "量子コンピュータを霊夢と魔理沙が3分で解説する動画を作って",
                                "今の台本をもっとテンポよく、ボケとツッコミを増やして",
                                "各シーンの最初に見出しテロップを入れて",
                                "ショート動画向けに60秒以内に縮めて",
                            ).forEach { s ->
                                SuggestionChip(onClick = { input = s }, label = { Text(s) })
                            }
                        }
                    }
                }
                itemsIndexed(state.aiChat) { _, m -> ChatBubble(m) }
                if (cards) item { Column { ChangeCards(state) } }
                if (state.aiThinking) {
                    item {
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            ContainedLoadingIndicator()
                            Spacer(Modifier.width(12.dp))
                            Column(Modifier.weight(1f)) {
                                val pr = state.aiProgress
                                Text(pr?.phase?.ifBlank { null } ?: "AI が考えています…")
                                if (pr != null && pr.chars > 0) Text("${pr.chars} 文字", style = MaterialTheme.typography.labelSmall)
                                if (pr != null && pr.tail.isNotBlank()) Text(pr.tail, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 3)
                            }
                            TextButton(onClick = { state.cancelAi() }) { Text("中止") }
                        }
                    }
                }
            }
            }
            if (!cards) FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp), modifier = Modifier.padding(top = 8.dp)) {
                FilterChip(selected = state.aiPartial, onClick = { state.aiPartial = !state.aiPartial }, label = { Text("選択した行だけ直す") },
                    leadingIcon = { Icon(Icons.Filled.EditNote, null, Modifier.size(18.dp)) })
                FilterChip(selected = state.aiStaged, onClick = { state.aiStaged = !state.aiStaged }, label = { Text("構成から作る(長尺)") },
                    leadingIcon = { Icon(Icons.Filled.AccountTree, null, Modifier.size(18.dp)) })
                FilterChip(selected = state.aiPolish, onClick = { state.aiPolish = !state.aiPolish }, label = { Text("推敲する") },
                    leadingIcon = { Icon(Icons.Filled.AutoFixHigh, null, Modifier.size(18.dp)) })
            }
            if (!cards && state.aiPendingScript != null && state.aiPendingDiff.isNotEmpty()) {
                val changed = state.aiPendingDiff.filter { it.firstOrNull() != "=" }
                Surface(shape = RoundedCornerShape(16.dp), color = MaterialTheme.colorScheme.surface, modifier = Modifier.fillMaxWidth().heightIn(max = 180.dp).padding(top = 6.dp)) {
                    Column(Modifier.verticalScroll(rememberScrollState()).padding(8.dp)) {
                        Text("変更点 (${changed.count { it[0] == "+" }} 行追加 / ${changed.count { it[0] == "-" }} 行削除)", style = MaterialTheme.typography.labelMedium)
                        changed.take(60).forEach { (op, line) ->
                            Text(
                                (if (op == "+") "+ " else "− ") + line,
                                fontFamily = FontFamily.Monospace,
                                style = MaterialTheme.typography.bodySmall,
                                color = if (op == "+") androidx.compose.ui.graphics.Color(0xFF2E7D32) else MaterialTheme.colorScheme.error,
                                maxLines = 1,
                            )
                        }
                    }
                }
            }
            state.aiPendingScript?.let {
                Surface(color = MaterialTheme.colorScheme.primaryContainer, shape = RoundedCornerShape(20.dp), modifier = Modifier.fillMaxWidth().padding(vertical = 8.dp)) {
                    Row(Modifier.padding(12.dp), verticalAlignment = Alignment.CenterVertically) {
                        Text(if (cards) "" else "検証済みの台本があります", Modifier.weight(1f), style = MaterialTheme.typography.labelLarge)
                        TextButton(onClick = { state.clearPending() }) { Text("使わない") }
                        Button(onClick = { state.applyPending() }, enabled = state.aiHunks.isEmpty() || state.aiAccepted.isNotEmpty(), shapes = ButtonDefaults.shapes()) {
                            Icon(Icons.Filled.PlayCircle, null)
                            Spacer(Modifier.width(6.dp))
                            Text(if (state.aiHunks.isNotEmpty() && state.aiAccepted.size < state.aiHunks.size) "選んだ変更を適用" else "適用")
                        }
                    }
                }
            }
            if (state.config.ai.apiKey.isBlank()) {
                Text("⚠ 設定 → AI で API キーを入力してください", color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodySmall)
            }
            OutlinedTextField(
                input,
                { input = it },
                placeholder = { Text("作りたい動画や直したい点を伝えてください（Ctrl+Enter で送信）") },
                modifier = Modifier.fillMaxWidth().onPreviewKeyEvent { e ->
                    if (e.type == KeyEventType.KeyDown && e.key == Key.Enter && (e.isCtrlPressed || e.isMetaPressed)) {
                        state.sendAi(input); input = ""; true
                    } else false
                },
                shape = RoundedCornerShape(24.dp),
                minLines = if (cards) 1 else 2,
                maxLines = 6,
                trailingIcon = {
                    IconButton(onClick = { state.sendAi(input); input = "" }, enabled = input.isNotBlank() && !state.aiThinking) {
                        Icon(Icons.AutoMirrored.Filled.Send, "送信")
                    }
                },
            )
        }
    }
}

@Composable
private fun ChatBubble(m: ChatMessage) {
    val user = m.role == "user"
    val cs = MaterialTheme.colorScheme
    Row(Modifier.fillMaxWidth(), horizontalArrangement = if (user) Arrangement.End else Arrangement.Start) {
        Surface(
            color = if (user) cs.primary else cs.surfaceContainerLowest,
            contentColor = if (user) cs.onPrimary else cs.onSurface,
            shape = RoundedCornerShape(20.dp, 20.dp, if (user) 4.dp else 20.dp, if (user) 20.dp else 4.dp),
            modifier = Modifier.widthIn(max = 340.dp),
        ) {
            SelectionContainer {
                Column(Modifier.padding(12.dp)) {
                    val parts = m.content.split("```")
                    parts.forEachIndexed { i, part ->
                        if (i % 2 == 1) {
                            val code = part.substringAfter('\n')
                            Surface(color = cs.surfaceContainerHighest, shape = RoundedCornerShape(12.dp), modifier = Modifier.padding(vertical = 4.dp)) {
                                Text(
                                    code.lines().take(40).joinToString("\n") + if (code.lines().size > 40) "\n…" else "",
                                    fontFamily = FontFamily.Monospace,
                                    style = MaterialTheme.typography.bodySmall,
                                    modifier = Modifier.padding(8.dp).horizontalScroll(rememberScrollState()),
                                )
                            }
                        } else if (part.isNotBlank()) {
                            Text(part.trim())
                        }
                    }
                }
            }
        }
    }
}


/** Keyframes: add at the playhead, presets, list with easing. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun KeyframeSection(state: AppState, item: Item) {
    HorizontalDivider()
    Row(verticalAlignment = Alignment.CenterVertically) {
        Text("キーフレーム", style = MaterialTheme.typography.titleSmall, modifier = Modifier.weight(1f))
        if (item.keyframes.isNotEmpty()) TextButton(onClick = { state.deleteKeyframe(item) }) { Text("すべて削除") }
    }
    Text(
        if (item.keyframes.isEmpty()) "再生位置で「追加」すると、その時点の位置・大きさを記録します。プレビューでドラッグすると、キーフレームがある項目は再生位置にキーフレームが付きます。"
        else "${item.keyframes.size} 個。プレビューで動かすと再生位置のキーフレームが更新されます。",
        style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
    )
    val inside = state.time >= item.start && state.time <= item.end
    FilledTonalButton(onClick = { state.addKeyframe(item) }, enabled = inside) {
        Icon(Icons.Filled.Add, null); Spacer(Modifier.width(6.dp)); Text(if (inside) "再生位置 (${formatTime(state.time - item.start)}) に追加" else "再生位置がこの項目の外です")
    }
    Text("ワンタッチ動き", style = MaterialTheme.typography.labelMedium)
    FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        listOf("zoom_in" to "ズームイン", "zoom_out" to "ズームアウト", "pan_left" to "左へ流す", "pan_right" to "右へ流す", "spin" to "回転登場", "bounce_in" to "バウンド登場", "float" to "ふわふわ").forEach { (id, label) ->
            SuggestionChip(onClick = { state.keyframePreset(item, id) }, label = { Text(label) })
        }
    }
    item.keyframes.forEach { k ->
        Row(verticalAlignment = Alignment.CenterVertically) {
            TextButton(onClick = { state.seek(item.start + k.t) }) { Text(formatTime(k.t)) }
            Text("x${(k.x * 100).toInt()} y${(k.y * 100).toInt()} ×${(k.scale * 100).toInt()}% ${k.rotation.toInt()}°", Modifier.weight(1f), style = MaterialTheme.typography.bodySmall)
            var menu by remember { mutableStateOf(false) }
            Box {
                TextButton(onClick = { menu = true }) { Text(k.ease.label) }
                DropdownMenu(menu, onDismissRequest = { menu = false }) {
                    Ease.entries.forEach { e ->
                        DropdownMenuItem(text = { Text(e.label) }, onClick = {
                            menu = false
                            state.updateItem(item.copy(keyframes = item.keyframes.map { if (it == k) it.copy(ease = e) else it }))
                        })
                    }
                }
            }
            IconButton(onClick = { state.deleteKeyframe(item, k.t) }) { Icon(Icons.Filled.Close, "削除", Modifier.size(18.dp)) }
        }
    }
}
