package studio.yukkuri.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.focusable
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ViewList
import androidx.compose.material.icons.filled.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.key.*
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import studio.yukkuri.data.*

/** Hosts every v3.0 dialog of the editor. */
@Composable
fun V3Dialogs(state: AppState) {
    if (state.showPalette) CommandPalette(state) { state.showPalette = false }
    if (state.showHistory) HistoryDialog(state) { state.showHistory = false }
    if (state.showScriptView) ScriptViewDialog(state) { state.showScriptView = false }
    if (state.showImport) ImportDialog(state) { state.showImport = false }
    if (state.showSounds) SoundsDialog(state) { state.showSounds = false }
    if (state.showMic) MicDialog(state) { state.showMic = false }
    if (state.showBundle) BundleDialog(state) { state.showBundle = false }
    if (state.showSaveTemplate) SaveTemplateDialog(state) { state.showSaveTemplate = false }
    state.editMarker?.let { m -> MarkerDialog(state, m) { state.editMarker = null } }
    state.showFindings?.let { (title, list) -> FindingsDialog(state, title, list) { state.showFindings = null } }
    state.silenceFor?.let { id -> SilenceDialog(state, id) { state.silenceFor = null } }
    state.aiAsk?.let { kind -> AiAskDialog(state, kind) { state.aiAsk = null } }
    if (state.showChanges && state.aiHunks.isNotEmpty()) ChangesDialog(state)
    state.aiVariants?.let { (part, list) -> VariantsDialog(state, part, list) { state.aiVariants = null } }
}

@Composable
private fun Hint(text: String) = Text(text, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)

@Composable
fun SwitchRow(label: String, value: Boolean, hint: String? = null, onChange: (Boolean) -> Unit) {
    Row(verticalAlignment = Alignment.CenterVertically) {
        Switch(value, onChange)
        Spacer(Modifier.width(8.dp))
        Column {
            Text(label)
            if (hint != null) Hint(hint)
        }
    }
}

// ---------------- command palette ----------------
@Composable
fun CommandPalette(state: AppState, onClose: () -> Unit) {
    var query by remember { mutableStateOf("") }
    var index by remember { mutableStateOf(0) }
    val focus = remember { FocusRequester() }
    val list = rememberLazyListState()
    val words = query.trim().lowercase().split(' ', '　').filter { it.isNotEmpty() }
    val found = remember(query) {
        editorCommands.filter { c ->
            c.id != "palette" && (!c.desktopOnly || state.platform.isDesktop) &&
                words.all { w -> (c.label + " " + c.search + " " + c.id).lowercase().contains(w) }
        }
    }
    fun start(c: EditorCommand) {
        onClose()
        c.action(state)
    }
    LaunchedEffect(Unit) { runCatching { focus.requestFocus() } }
    LaunchedEffect(query) { index = 0 }
    LaunchedEffect(index) { if (found.isNotEmpty()) list.scrollToItem((index - 3).coerceAtLeast(0)) }
    AlertDialog(
        onDismissRequest = onClose,
        title = {
            OutlinedTextField(
                query, { query = it },
                leadingIcon = { Icon(Icons.Filled.Search, null) },
                placeholder = { Text("やりたいことを入力（例: 効果音、書き出し）") },
                singleLine = true,
                shape = RoundedCornerShape(28.dp),
                modifier = Modifier.fillMaxWidth().focusRequester(focus).onPreviewKeyEvent { e ->
                    if (e.type != KeyEventType.KeyDown) return@onPreviewKeyEvent false
                    when (e.key) {
                        Key.DirectionDown -> { index = (index + 1).coerceAtMost((found.size - 1).coerceAtLeast(0)); true }
                        Key.DirectionUp -> { index = (index - 1).coerceAtLeast(0); true }
                        Key.Enter, Key.NumPadEnter -> { found.getOrNull(index)?.let(::start); true }
                        else -> false
                    }
                },
            )
        },
        text = {
            LazyColumn(Modifier.widthIn(max = 560.dp).fillMaxWidth().heightIn(max = 420.dp), state = list) {
                itemsIndexed(found, key = { _, c -> c.id }) { i, c ->
                    Row(
                        Modifier.fillMaxWidth().clip(RoundedCornerShape(12.dp))
                            .background(if (i == index) MaterialTheme.colorScheme.secondaryContainer else Color.Transparent)
                            .clickable { start(c) }.padding(horizontal = 12.dp, vertical = 10.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Icon(c.icon, null, Modifier.size(20.dp))
                        Text(c.label, Modifier.weight(1f).padding(horizontal = 12.dp), color = MaterialTheme.colorScheme.onSurface)
                        Text(prettyShortcut(state.keysOf(c)), style = MaterialTheme.typography.labelMedium)
                    }
                }
                if (found.isEmpty()) item { Text("見つかりませんでした", Modifier.padding(12.dp)) }
            }
        },
        confirmButton = { TextButton(onClick = onClose) { Text("閉じる") } },
    )
}

// ---------------- shortcuts ----------------
@Composable
fun ShortcutsDialog(state: AppState, onClose: () -> Unit) {
    var editing by remember { mutableStateOf<EditorCommand?>(null) }
    AlertDialog(
        onDismissRequest = onClose,
        icon = { Icon(Icons.Filled.Keyboard, null) },
        title = { Text("ショートカット") },
        text = {
            Column(Modifier.widthIn(max = 560.dp).fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                Hint("キーの部分を押すと変更できます。マウス: Ctrl/Shift+クリックで複数選択（タッチは長押し）、Alt+ドラッグでスナップなし。")
                LazyColumn(Modifier.heightIn(max = 460.dp)) {
                    itemsIndexed(editorCommands.filter { !it.desktopOnly || state.platform.isDesktop }, key = { _, c -> c.id }) { _, c ->
                        Row(Modifier.fillMaxWidth().padding(vertical = 1.dp), verticalAlignment = Alignment.CenterVertically) {
                            Text(c.label, Modifier.weight(1f), style = MaterialTheme.typography.bodyMedium)
                            val keys = prettyShortcut(state.keysOf(c))
                            val custom = c.id in state.config.shortcuts
                            TextButton(onClick = { editing = c }) {
                                Text(keys.ifEmpty { "なし" }, fontWeight = if (custom) FontWeight.Bold else null, color = if (keys.isEmpty()) MaterialTheme.colorScheme.outline else MaterialTheme.colorScheme.primary)
                            }
                        }
                    }
                }
            }
        },
        confirmButton = { TextButton(onClick = onClose) { Text("閉じる") } },
        dismissButton = {
            if (state.config.shortcuts.isNotEmpty()) TextButton(onClick = { state.saveConfigQuiet(state.config.copy(shortcuts = emptyMap())) }) { Text("すべて最初の設定に戻す") }
        },
    )
    editing?.let { c ->
        var pressed by remember(c.id) { mutableStateOf<String?>(null) }
        val focus = remember(c.id) { FocusRequester() }
        LaunchedEffect(c.id) { delay(50); runCatching { focus.requestFocus() } }
        val other = pressed?.let { k -> editorCommands.firstOrNull { it.id != c.id && k in state.keysOf(it).split('|') } }
        fun store(keys: String?) {
            var m = state.config.shortcuts
            m = if (keys == null || keys == c.keys) m - c.id else m + (c.id to keys)
            // one key does one thing: take it away from the command that had it
            if (keys != null && other != null) m = m + (other.id to state.keysOf(other).split('|').filter { it != keys }.joinToString("|"))
            state.saveConfigQuiet(state.config.copy(shortcuts = m))
            editing = null
        }
        AlertDialog(
            onDismissRequest = { editing = null },
            title = { Text("「${c.label}」のキー") },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Surface(shape = RoundedCornerShape(16.dp), color = MaterialTheme.colorScheme.secondaryContainer, modifier = Modifier.fillMaxWidth()
                        .focusRequester(focus).focusable()
                        .onPreviewKeyEvent { e ->
                            if (e.type == KeyEventType.KeyDown) shortcutName(e)?.let { pressed = it }
                            true
                        }.clickable { runCatching { focus.requestFocus() } }) {
                        Text(pressed?.let(::prettyShortcut) ?: "使いたいキーを押してください", Modifier.padding(20.dp), style = MaterialTheme.typography.titleMedium)
                    }
                    if (other != null) Text("今は「${other.label}」に使われています。保存すると、そちらからは外れます。", color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodySmall)
                }
            },
            confirmButton = { Button(onClick = { store(pressed) }, enabled = pressed != null) { Text("保存") } },
            dismissButton = {
                Row {
                    TextButton(onClick = { store("") }) { Text("なしにする") }
                    TextButton(onClick = { store(null) }) { Text("最初の設定") }
                    TextButton(onClick = { editing = null }) { Text("キャンセル") }
                }
            },
        )
    }
}

// ---------------- history ----------------
@Composable
fun HistoryDialog(state: AppState, onClose: () -> Unit) {
    var h by remember { mutableStateOf<History?>(null) }
    val list = rememberLazyListState()
    LaunchedEffect(state.project) { state.loadHistory { h = it } }
    LaunchedEffect(h?.current) { h?.let { list.scrollToItem((it.current - 4).coerceAtLeast(0)) } }
    AlertDialog(
        onDismissRequest = onClose,
        icon = { Icon(Icons.Filled.History, null) },
        title = { Text("作業の履歴") },
        text = {
            Column(Modifier.widthIn(max = 480.dp).fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                Hint("押した時点に戻ります。戻ったあとでも、新しい編集をするまでは先へ進めます。")
                LazyColumn(Modifier.heightIn(max = 420.dp).fillMaxWidth(), state = list) {
                    itemsIndexed(h?.labels.orEmpty()) { i, l ->
                        val cur = i == h?.current
                        val future = i > (h?.current ?: 0)
                        Row(
                            Modifier.fillMaxWidth().clip(RoundedCornerShape(10.dp))
                                .background(if (cur) MaterialTheme.colorScheme.primaryContainer else Color.Transparent)
                                .clickable { if (!cur) state.jumpHistory(i) }.padding(horizontal = 12.dp, vertical = 8.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Text("$i", Modifier.width(36.dp), style = MaterialTheme.typography.labelMedium)
                            Text(l, Modifier.weight(1f), maxLines = 1, overflow = TextOverflow.Ellipsis, color = if (future) MaterialTheme.colorScheme.outline else MaterialTheme.colorScheme.onSurface)
                            if (cur) Text("今ここ", style = MaterialTheme.typography.labelMedium)
                        }
                    }
                }
            }
        },
        confirmButton = { TextButton(onClick = onClose) { Text("閉じる") } },
    )
}

// ---------------- script view ----------------
@Composable
fun ScriptViewDialog(state: AppState, onClose: () -> Unit) {
    val p = state.project ?: return
    val lines = p.lines
    val list = rememberLazyListState()
    var dragId by remember { mutableStateOf<String?>(null) }
    var dragY by remember { mutableStateOf(0f) }
    // the row the dragged line would be placed before (lines.size = end)
    var target by remember { mutableStateOf(-1) }
    fun place(id: String, before: Int) {
        val from = lines.indexOfFirst { it.id == id }
        if (from < 0 || before == from || before == from + 1) return
        state.moveLine(id, lines.getOrNull(before)?.id)
    }
    LaunchedEffect(Unit) { lines.indexOfFirst { it.end > state.time }.takeIf { it > 0 }?.let { list.scrollToItem((it - 1).coerceAtLeast(0)) } }
    AlertDialog(
        onDismissRequest = onClose,
        modifier = Modifier.widthIn(max = 860.dp).fillMaxWidth(0.95f),
        properties = androidx.compose.ui.window.DialogProperties(usePlatformDefaultWidth = false),
        icon = { Icon(Icons.AutoMirrored.Filled.ViewList, null) },
        title = { Text("台本ビュー") },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                    OutlinedButton(onClick = { state.runLint() }) { Icon(Icons.Filled.Spellcheck, null); Spacer(Modifier.width(6.dp)); Text("台本チェック") }
                    OutlinedButton(onClick = { state.showImport = true }) { Icon(Icons.Filled.FileOpen, null); Spacer(Modifier.width(6.dp)); Text("取り込み") }
                }
                Hint("左の取っ手をドラッグすると並べ替えられます。セリフに付いたテロップや効果音も一緒に動きます。")
                if (lines.isEmpty()) Text("まだセリフがありません。下の入力欄から追加するか、「取り込み」を使ってください。")
                LazyColumn(Modifier.fillMaxWidth().heightIn(max = 520.dp), state = list, verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    itemsIndexed(lines, key = { _, it -> it.id }) { i, item ->
                        val k = item.kind as ItemKind.Line
                        val c = p.character(k.character)
                        val col = c?.outline?.let { Color(it.r, it.g, it.b) } ?: MaterialTheme.colorScheme.primary
                        Column {
                            if (dragId != null && target == i) HorizontalDivider(thickness = 3.dp, color = MaterialTheme.colorScheme.primary)
                            Surface(
                                shape = RoundedCornerShape(12.dp),
                                color = when {
                                    dragId == item.id -> MaterialTheme.colorScheme.primaryContainer
                                    state.time >= item.start && state.time < item.end -> MaterialTheme.colorScheme.secondaryContainer
                                    else -> MaterialTheme.colorScheme.surfaceContainerLow
                                },
                            ) {
                                Row(Modifier.fillMaxWidth().padding(end = 4.dp), verticalAlignment = Alignment.CenterVertically) {
                                    Icon(
                                        Icons.Filled.DragIndicator, "並べ替え",
                                        Modifier.size(36.dp).padding(6.dp).pointerInput(item.id, lines) {
                                            detectDragGestures(
                                                onDragStart = { o ->
                                                    dragId = item.id
                                                    dragY = (list.layoutInfo.visibleItemsInfo.firstOrNull { it.key == item.id }?.offset ?: 0) + o.y
                                                    target = i
                                                },
                                                onDragEnd = { dragId?.let { place(it, target) }; dragId = null; target = -1 },
                                                onDragCancel = { dragId = null; target = -1 },
                                            ) { ch, d ->
                                                ch.consume()
                                                dragY += d.y
                                                val vis = list.layoutInfo.visibleItemsInfo
                                                val hit = vis.firstOrNull { dragY < it.offset + it.size / 2 }
                                                target = hit?.index ?: ((vis.lastOrNull()?.index ?: -1) + 1)
                                                // scroll when dragged to an edge
                                                val h = list.layoutInfo.viewportSize.height
                                                if (dragY < 30) { list.dispatchRawDelta(-14f) } else if (dragY > h - 30) { list.dispatchRawDelta(14f) }
                                            }
                                        },
                                    )
                                    TextButton(onClick = { state.select(item.id); state.seek(item.start + 0.01) }, contentPadding = PaddingValues(4.dp)) { Text(formatTime(item.start).substringBefore('.'), style = MaterialTheme.typography.labelSmall) }
                                    var who by remember { mutableStateOf(false) }
                                    Box {
                                        TextButton(onClick = { who = true }, contentPadding = PaddingValues(horizontal = 6.dp)) { Text(c?.name ?: k.character, color = col, fontWeight = FontWeight.Bold, maxLines = 1) }
                                        DropdownMenu(who, onDismissRequest = { who = false }) {
                                            p.characters.forEach { x -> DropdownMenuItem(text = { Text(x.name) }, onClick = { who = false; state.updateItem(item.copy(kind = k.copy(character = x.id)), synth = true) }) }
                                        }
                                    }
                                    var face by remember { mutableStateOf(false) }
                                    Box {
                                        TextButton(onClick = { face = true }, contentPadding = PaddingValues(4.dp)) { Text(k.expression.label, style = MaterialTheme.typography.labelMedium) }
                                        DropdownMenu(face, onDismissRequest = { face = false }) {
                                            Expression.entries.forEach { x -> DropdownMenuItem(text = { Text(x.label) }, onClick = { face = false; state.updateItem(item.copy(kind = k.copy(expression = x)), synth = true) }) }
                                        }
                                    }
                                    LineText(state, item, k, Modifier.weight(1f))
                                    IconButton(onClick = { place(item.id, i - 1) }, enabled = i > 0, modifier = Modifier.size(32.dp)) { Icon(Icons.Filled.KeyboardArrowUp, "上へ") }
                                    IconButton(onClick = { place(item.id, i + 2) }, enabled = i < lines.lastIndex, modifier = Modifier.size(32.dp)) { Icon(Icons.Filled.KeyboardArrowDown, "下へ") }
                                    IconButton(onClick = { state.run("ripple_delete", mapOf("ids" to enc(listOf(item.id)))) }, modifier = Modifier.size(32.dp)) { Icon(Icons.Filled.Delete, "削除", Modifier.size(18.dp)) }
                                }
                            }
                            if (dragId != null && target == lines.size && i == lines.lastIndex) HorizontalDivider(thickness = 3.dp, color = MaterialTheme.colorScheme.primary)
                        }
                    }
                }
                InputBar(state)
            }
        },
        confirmButton = { TextButton(onClick = onClose) { Text("閉じる") } },
    )
}

/** One line of dialogue, edited in place: saved with Enter or when the field loses the focus. */
@Composable
private fun LineText(state: AppState, item: Item, k: ItemKind.Line, modifier: Modifier) {
    var text by remember(item.id, k.text) { mutableStateOf(k.text) }
    var had by remember { mutableStateOf(false) }
    fun save() {
        if (text.isNotBlank() && text != k.text) state.updateItem(item.copy(kind = k.copy(text = text.trim(), reading = null), extra = item.extra.copy(tune = emptyList())), synth = true)
    }
    androidx.compose.foundation.text.BasicTextField(
        text, { text = it },
        textStyle = MaterialTheme.typography.bodyMedium.copy(color = MaterialTheme.colorScheme.onSurface),
        cursorBrush = androidx.compose.ui.graphics.SolidColor(MaterialTheme.colorScheme.primary),
        singleLine = true,
        modifier = modifier.padding(vertical = 8.dp).onFocusChanged { f ->
            if (had && !f.isFocused) save()
            had = f.isFocused
        }.onPreviewKeyEvent { e ->
            if (e.type == KeyEventType.KeyDown && (e.key == Key.Enter || e.key == Key.NumPadEnter)) { save(); true } else false
        },
    )
}

@Composable
fun ImportDialog(state: AppState, onClose: () -> Unit) {
    val p = state.project ?: return
    var path by remember { mutableStateOf<String?>(null) }
    var text by remember { mutableStateOf("") }
    var replace by remember { mutableStateOf(false) }
    var lines by remember { mutableStateOf<List<ImportedLine>>(emptyList()) }
    LaunchedEffect(text, path) {
        if (path == null && text.isBlank()) { lines = emptyList(); return@LaunchedEffect }
        delay(300)
        lines = emptyList()
        state.importPreview(path, text.takeIf { path == null }) { lines = it }
    }
    AlertDialog(
        onDismissRequest = onClose,
        icon = { Icon(Icons.Filled.FileOpen, null) },
        title = { Text("台本の取り込み") },
        text = {
            Column(Modifier.widthIn(max = 640.dp).fillMaxWidth().verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Hint("テキスト・CSV・字幕（SRT）を読めます。「霊夢: こんにちは」の形なら話者も自動で分けます。名前がない行は、登場キャラクターに交互に割り当てます。")
                Row(verticalAlignment = Alignment.CenterVertically) {
                    OutlinedButton(onClick = { state.launch { state.platform.pickOpen("台本ファイル", listOf("txt", "csv", "tsv", "srt", "md"))?.let { path = it } } }) { Icon(Icons.Filled.FolderOpen, null); Spacer(Modifier.width(6.dp)); Text("ファイルを選ぶ") }
                    path?.let { f ->
                        Text(f.substringAfterLast('/').substringAfterLast('\\'), Modifier.weight(1f).padding(horizontal = 8.dp), maxLines = 1, overflow = TextOverflow.Ellipsis)
                        IconButton(onClick = { path = null }) { Icon(Icons.Filled.Close, "取り消し") }
                    }
                }
                if (path == null) OutlinedTextField(text, { text = it }, label = { Text("または、ここに貼り付け") }, minLines = 5, maxLines = 10, modifier = Modifier.fillMaxWidth())
                if (lines.isNotEmpty()) {
                    Text("${lines.size} 個のセリフ", style = MaterialTheme.typography.titleSmall)
                    lines.take(12).forEach { l -> Text("${p.character(l.character)?.name ?: l.character}: ${l.text}", style = MaterialTheme.typography.bodySmall, maxLines = 1, overflow = TextOverflow.Ellipsis) }
                    if (lines.size > 12) Hint("ほか ${lines.size - 12} 個")
                }
                SwitchRow("今のセリフをすべて消して置き換える", replace, "オフなら最後のセリフの後ろに追加します") { replace = it }
            }
        },
        confirmButton = { Button(onClick = { state.importApply(path, text.takeIf { path == null }, replace); onClose() }, enabled = lines.isNotEmpty()) { Text("取り込む") } },
        dismissButton = { TextButton(onClick = onClose) { Text("キャンセル") } },
    )
}

// ---------------- checks ----------------
@Composable
fun FindingRow(state: AppState, f: Finding, onGo: () -> Unit) {
    val cs = MaterialTheme.colorScheme
    Row(
        Modifier.fillMaxWidth().clip(RoundedCornerShape(12.dp)).clickable { state.goTo(f); onGo() }.padding(horizontal = 8.dp, vertical = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(
            when (f.level) { "error" -> Icons.Filled.Error; "warning" -> Icons.Filled.Warning; else -> Icons.Filled.Info }, null,
            tint = when (f.level) { "error" -> cs.error; "warning" -> Color(0xFFE69500); else -> cs.primary },
        )
        Text(formatTime(f.t).substringBefore('.'), Modifier.padding(horizontal = 8.dp), style = MaterialTheme.typography.labelMedium)
        Column(Modifier.weight(1f)) {
            Text(f.message, style = MaterialTheme.typography.bodyMedium)
            if (f.suggestion.isNotBlank()) Hint("→ " + f.suggestion)
        }
    }
}

@Composable
fun FindingsDialog(state: AppState, title: String, list: List<Finding>, onClose: () -> Unit) {
    AlertDialog(
        onDismissRequest = onClose,
        icon = { Icon(Icons.Filled.RateReview, null) },
        title = { Text(title) },
        text = {
            Column(Modifier.widthIn(max = 600.dp).fillMaxWidth()) {
                if (list.isEmpty()) Text("気になる点はありませんでした。")
                else Hint("押すとその場所に移動します。")
                LazyColumn(Modifier.heightIn(max = 460.dp)) { itemsIndexed(list) { _, f -> FindingRow(state, f, onClose) } }
            }
        },
        confirmButton = { TextButton(onClick = onClose) { Text("閉じる") } },
    )
}

// ---------------- sounds ----------------
@Composable
fun SoundsDialog(state: AppState, onClose: () -> Unit) {
    var se by remember { mutableStateOf<List<BuiltinSound>>(emptyList()) }
    var bgm by remember { mutableStateOf<List<BuiltinSound>>(emptyList()) }
    var tab by remember { mutableStateOf(0) }
    LaunchedEffect(Unit) { state.builtinSounds { a, b -> se = a; bgm = b } }
    fun close() { state.stopSound(); onClose() }
    AlertDialog(
        onDismissRequest = ::close,
        icon = { Icon(Icons.Filled.LibraryMusic, null) },
        title = { Text("内蔵の効果音・BGM") },
        text = {
            Column(Modifier.widthIn(max = 520.dp).fillMaxWidth()) {
                Hint("アプリがその場で作る音なので、ファイルもクレジット表記もいりません。")
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    listOf("効果音", "BGM").forEachIndexed { i, t -> FilterChip(selected = tab == i, onClick = { tab = i }, label = { Text(t) }) }
                }
                LazyColumn(Modifier.heightIn(max = 440.dp)) {
                    itemsIndexed(if (tab == 0) se else bgm, key = { _, s -> s.path }) { _, s ->
                        Row(Modifier.fillMaxWidth().padding(vertical = 2.dp), verticalAlignment = Alignment.CenterVertically) {
                            IconButton(onClick = { state.previewSound(s.path) }) { Icon(Icons.Filled.PlayCircle, "聞く") }
                            Column(Modifier.weight(1f)) {
                                Text(s.name)
                                if (s.use.isNotBlank()) Hint(s.use)
                            }
                            FilledTonalButton(onClick = { state.addSound(s.path, tab == 1); state.toast("「${s.name}」を追加しました") }) { Text("追加") }
                        }
                    }
                }
            }
        },
        confirmButton = { TextButton(onClick = ::close) { Text("閉じる") } },
        dismissButton = { TextButton(onClick = { state.stopSound() }) { Text("音を止める") } },
    )
}

@Composable
fun MicDialog(state: AppState, onClose: () -> Unit) {
    var st by remember { mutableStateOf<MicStatus?>(null) }
    val at = remember { state.time }
    LaunchedEffect(Unit) {
        while (isActive) {
            st = runCatching { state.micStatus() }.getOrNull()
            delay(100)
        }
    }
    val recording = st?.recording == true
    fun close() {
        if (recording) state.micStop(at, discard = true)
        onClose()
    }
    AlertDialog(
        onDismissRequest = { if (!recording) close() },
        icon = { Icon(Icons.Filled.Mic, null, tint = if (recording) MaterialTheme.colorScheme.error else LocalContentColor.current) },
        title = { Text("マイクで録音") },
        text = {
            Column(Modifier.widthIn(max = 420.dp).fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                when {
                    st == null -> Text("マイクを確認しています…")
                    st?.available == false -> Text("使えるマイクが見つかりません。マイクをつなぎ、Windows の設定 → プライバシー → マイク で許可してください。", color = MaterialTheme.colorScheme.error)
                    else -> {
                        Text(if (recording) formatTime(st!!.seconds) else "再生位置（${formatTime(at)}）に録音を置きます", style = MaterialTheme.typography.titleMedium)
                        LinearProgressIndicator(progress = { (st?.level ?: 0f).coerceIn(0f, 1f) }, modifier = Modifier.fillMaxWidth().height(10.dp))
                        Hint("録音には自動で弱いノイズ軽減がかかります。あとで「音の加工」から変えられます。")
                    }
                }
            }
        },
        confirmButton = {
            if (recording) Button(onClick = { state.micStop(at, discard = false); onClose() }) { Icon(Icons.Filled.Stop, null); Spacer(Modifier.width(6.dp)); Text("止めて追加") }
            else Button(onClick = { state.stop(); state.micStart() }, enabled = st?.available == true) { Icon(Icons.Filled.FiberManualRecord, null); Spacer(Modifier.width(6.dp)); Text("録音開始") }
        },
        dismissButton = { TextButton(onClick = ::close) { Text(if (recording) "やめて破棄" else "閉じる") } },
    )
}

@Composable
fun SilenceDialog(state: AppState, id: String, onClose: () -> Unit) {
    var db by remember { mutableStateOf(-35f) }
    var min by remember { mutableStateOf(0.6f) }
    var ripple by remember { mutableStateOf(true) }
    var found by remember { mutableStateOf<Silence?>(null) }
    LaunchedEffect(db, min) {
        found = null
        delay(400)
        state.findSilence(id, db, min) { found = it }
    }
    AlertDialog(
        onDismissRequest = onClose,
        icon = { Icon(Icons.Filled.ContentCut, null) },
        title = { Text("無音をカット") },
        text = {
            Column(Modifier.widthIn(max = 480.dp).fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(found?.let { if (it.ranges.isEmpty()) "無音は見つかりませんでした。下のつまみで条件を変えてみてください。" else "${it.ranges.size} か所・合計 ${formatTime(it.total)} の無音があります。" } ?: "探しています…")
                LabeledSlider("この音量より小さければ無音とみなす", db, -60f..-15f, { "${it.toInt()} dB" }) { db = it }
                LabeledSlider("この長さより短い間は残す", min, 0.2f..3f, { "${(it * 10).toInt() / 10.0} 秒" }) { min = it }
                SwitchRow("後ろのアイテムもまとめて詰める", ripple, "オフなら動画トラックだけ詰めます") { ripple = it }
            }
        },
        confirmButton = { Button(onClick = { found?.let { state.cutSilence(id, it, ripple) }; onClose() }, enabled = found?.ranges?.isNotEmpty() == true) { Text("カットする") } },
        dismissButton = { TextButton(onClick = onClose) { Text("キャンセル") } },
    )
}

// ---------------- markers ----------------
val labelColors = listOf(Rgba(255, 180, 0), Rgba(230, 60, 60), Rgba(60, 170, 90), Rgba(50, 120, 230), Rgba(160, 80, 200), Rgba(120, 120, 130))

@Composable
fun ColorDots(selected: Rgba?, onPick: (Rgba) -> Unit) {
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        labelColors.forEach { c ->
            Box(Modifier.size(if (c == selected) 30.dp else 24.dp).clip(RoundedCornerShape(15.dp)).background(Color(c.r, c.g, c.b)).clickable { onPick(c) })
        }
    }
}

@Composable
fun MarkerDialog(state: AppState, m: Marker, onClose: () -> Unit) {
    var text by remember { mutableStateOf(m.text) }
    var color by remember { mutableStateOf(m.color) }
    var t by remember { mutableStateOf(m.t) }
    AlertDialog(
        onDismissRequest = onClose,
        icon = { Icon(Icons.Filled.Bookmark, null, tint = Color(color.r, color.g, color.b)) },
        title = { Text(if (m.id.isEmpty()) "マーカーを付ける" else "マーカー") },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                OutlinedTextField(text, { text = it }, label = { Text("メモ") }, singleLine = true)
                NumberField("時刻 (秒)", t) { t = it.coerceAtLeast(0.0) }
                ColorDots(color) { color = it }
                Hint("自分用の目印です。動画には出ません。アイテムや再生位置がぴったり付きます。")
            }
        },
        confirmButton = { Button(onClick = { state.setMarker(Marker(m.id, t, text.trim(), color)); onClose() }) { Text("保存") } },
        dismissButton = {
            Row {
                if (m.id.isNotEmpty()) TextButton(onClick = { state.deleteMarker(m.id); onClose() }) { Text("削除") }
                TextButton(onClick = onClose) { Text("キャンセル") }
            }
        },
    )
}

// ---------------- templates ----------------
@Composable
fun SaveTemplateDialog(state: AppState, onClose: () -> Unit) {
    var name by remember { mutableStateOf(state.project?.name ?: "") }
    var content by remember { mutableStateOf(false) }
    val exists = state.projectTemplates.any { it.user && it.name == name.trim() }
    AlertDialog(
        onDismissRequest = onClose,
        icon = { Icon(Icons.Filled.DashboardCustomize, null) },
        title = { Text("テンプレートとして保存") },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedTextField(name, { name = it }, label = { Text("名前") }, singleLine = true)
                SwitchRow("タイムラインの中身も入れる", content, "オフならキャラクターと動画設定だけを保存します") { content = it }
                if (exists) Text("同じ名前のテンプレートを上書きします", color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodySmall)
            }
        },
        confirmButton = { Button(onClick = { state.saveProjectTemplate(name.trim(), content); onClose() }, enabled = name.isNotBlank()) { Text(if (exists) "上書き保存" else "保存") } },
        dismissButton = { TextButton(onClick = onClose) { Text("キャンセル") } },
    )
}

// ---------------- bundle ----------------
@Composable
fun BundleDialog(state: AppState, onClose: () -> Unit) {
    val p = state.project ?: return
    var parts by remember { mutableStateOf(setOf("video", "thumbnail", "srt", "chapters")) }
    var dir by remember { mutableStateOf(state.projectPath?.let { it.dropLast(it.substringAfterLast('/').substringAfterLast('\\').length) + p.name + "_投稿用" } ?: "") }
    AlertDialog(
        onDismissRequest = onClose,
        icon = { Icon(Icons.Filled.FolderZip, null) },
        title = { Text("投稿用にまとめて書き出し") },
        text = {
            Column(Modifier.widthIn(max = 520.dp).fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                listOf(
                    "video" to "動画 (mp4)", "vertical" to "縦型のショート動画 (9:16)", "audio" to "音声だけ (wav)",
                    "thumbnail" to "サムネイル (png)", "srt" to "字幕 (srt)", "chapters" to "YouTube のチャプター", "script" to "台本 (YKScript)",
                ).forEach { (id, label) ->
                    Row(Modifier.fillMaxWidth().clip(RoundedCornerShape(8.dp)).clickable { parts = if (id in parts) parts - id else parts + id }, verticalAlignment = Alignment.CenterVertically) {
                        Checkbox(id in parts, null, Modifier.padding(8.dp))
                        Text(label)
                    }
                }
                if (state.platform.isDesktop) Row(verticalAlignment = Alignment.CenterVertically) {
                    OutlinedTextField(dir, { dir = it }, label = { Text("保存先のフォルダ") }, singleLine = true, modifier = Modifier.weight(1f))
                    IconButton(onClick = { state.launch { state.platform.pickDirectory("保存先のフォルダ")?.let { dir = it } } }) { Icon(Icons.Filled.FolderOpen, "参照") }
                }
                Hint("動画と音声は書き出しキューで順番に処理します。その間も編集を続けられます。")
            }
        },
        confirmButton = {
            Button(onClick = {
                state.launch {
                    // phones: the app's own movie folder (shared from the queue afterwards)
                    val to = if (state.platform.isDesktop) dir else (state.platform.pickSave("保存先", p.name, "mp4") ?: return@launch).removeSuffix(".mp4") + "_投稿用"
                    state.exportBundle(to, parts.toList(), ExportOptions(path = "", encoder = state.config.defaultEncoder, fps = p.settings.fps))
                }
                onClose()
            }, enabled = parts.isNotEmpty() && (dir.isNotBlank() || !state.platform.isDesktop)) { Text("書き出す") }
        },
        dismissButton = { TextButton(onClick = onClose) { Text("キャンセル") } },
    )
}

// ---------------- AI ----------------
@Composable
fun AiAskDialog(state: AppState, kind: String, onClose: () -> Unit) {
    var wish by remember { mutableStateOf("") }
    val direct = kind == "direct"
    val part = if (kind == "ending") "オチ" else "冒頭"
    AlertDialog(
        onDismissRequest = onClose,
        icon = { Icon(if (direct) Icons.Filled.TheaterComedy else Icons.Filled.FormatListNumbered, null) },
        title = { Text(if (direct) "一本まるごと演出" else "${part}の案を3つ") },
        text = {
            Column(Modifier.widthIn(max = 500.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                Text(
                    if (direct) "表情・場面転換・テロップ・図解・効果音・BGM・エフェクトを AI がまとめて付けます。セリフは一字も変えません。結果はカードで1つずつ選べます。"
                    else "AI が違う切り口の案を3つ出します。声を聞き比べてから、気に入ったものだけを使えます。"
                )
                Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    (if (direct) listOf("にぎやかに", "落ち着いた雰囲気で", "ホラー風に", "効果音は控えめに") else listOf("驚かせる", "笑える感じ", "静かに", "問いかけで")).forEach { t -> SuggestionChip(onClick = { wish = t }, label = { Text(t) }) }
                }
                OutlinedTextField(wish, { wish = it }, label = { Text("希望（なくても大丈夫）") }, modifier = Modifier.fillMaxWidth())
                if (state.config.ai.apiKey.isBlank()) Text("⚠ 設定 → AI で API キーを設定してください", color = MaterialTheme.colorScheme.error)
            }
        },
        confirmButton = { Button(onClick = { onClose(); if (direct) state.aiDirect(wish.trim()) else state.aiVariants(kind == "ending", wish.trim()) }, enabled = !state.aiThinking) { Text("頼む") } },
        dismissButton = { TextButton(onClick = onClose) { Text("キャンセル") } },
    )
}

@Composable
fun ChangesDialog(state: AppState) {
    AlertDialog(
        onDismissRequest = { state.showChanges = false },
        icon = { Icon(Icons.Filled.AutoAwesome, null) },
        title = { Text("AIの変更") },
        text = {
            Column(Modifier.widthIn(max = 680.dp).fillMaxWidth()) {
                Hint("使いたい変更だけを選べます。適用したあとも Ctrl+Z で戻せます。")
                LazyColumn(Modifier.heightIn(max = 540.dp)) { item { Column { ChangeCards(state) } } }
            }
        },
        confirmButton = { Button(onClick = { state.applyPending() }, enabled = state.aiAccepted.isNotEmpty() && state.busy == null) { Text("${state.aiAccepted.size} 件を適用") } },
        dismissButton = {
            Row {
                TextButton(onClick = { state.clearPending() }) { Text("使わない") }
                TextButton(onClick = { state.showChanges = false }) { Text("あとで決める") }
            }
        },
    )
}

@Composable
fun VariantsDialog(state: AppState, part: String, list: List<AiVariant>, onClose: () -> Unit) {
    val p = state.project ?: return
    fun close() { state.stopSound(); onClose() }
    AlertDialog(
        onDismissRequest = ::close,
        icon = { Icon(Icons.Filled.FormatListNumbered, null) },
        title = { Text("${part}の案") },
        text = {
            Column(Modifier.widthIn(max = 640.dp).fillMaxWidth().verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                list.forEachIndexed { i, v ->
                    OutlinedCard(shape = RoundedCornerShape(20.dp), modifier = Modifier.fillMaxWidth()) {
                        Column(Modifier.padding(14.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                            Text("案${i + 1}  ${v.title}", style = MaterialTheme.typography.titleMedium)
                            if (v.reason.isNotBlank()) Hint(v.reason)
                            v.lines.forEach { l ->
                                val c = p.character(l.getOrElse(0) { "" })
                                Text("${c?.name ?: l.getOrElse(0) { "" }}: ${displayText(l.getOrElse(1) { "" })}", style = MaterialTheme.typography.bodyMedium)
                            }
                            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                OutlinedButton(onClick = { state.listen(v.lines) }, enabled = v.lines.isNotEmpty()) { Icon(Icons.Filled.Hearing, null); Spacer(Modifier.width(6.dp)); Text("聞いてみる") }
                                Button(onClick = { state.stopSound(); state.applyVariant(v) }) { Text("この案を使う") }
                            }
                        }
                    }
                }
            }
        },
        confirmButton = { TextButton(onClick = ::close) { Text("どれも使わない") } },
    )
}

// ---------------- update / guide ----------------
@Composable
fun UpdateFailedDialog(state: AppState) {
    val (want, cur) = state.updateFailed ?: return
    AlertDialog(
        onDismissRequest = { state.updateFailed = null },
        icon = { Icon(Icons.Filled.SystemUpdateAlt, null) },
        title = { Text("アップデートが終わっていません") },
        text = {
            Text("v$want への更新を始めましたが、今も v$cur のままです。作ったプロジェクトや設定はそのまま残っています。\n\nセキュリティソフトやアプリの開きっぱなしが原因のことが多いです。もう一度試すか、ダウンロードページからインストーラーを直接実行してください。")
        },
        confirmButton = {
            Button(onClick = {
                state.updateFailed = null
                state.launch { state.checkUpdate(silent = false); if (state.update?.available == true) state.installUpdate() }
            }) { Text("もう一度更新する") }
        },
        dismissButton = {
            Row {
                TextButton(onClick = { state.updateFailed = null; state.platform.openUrl("https://github.com/chi20253032/Yukkuri-Studio/releases/latest") }) { Text("ダウンロードページ") }
                TextButton(onClick = { state.updateFailed = null }) { Text("あとで") }
            }
        },
    )
}

private val guideSteps = listOf(
    "下の入力欄にセリフを書いて、Enter を押してみましょう",
    "再生ボタン（または Space）で、声と口の動きを確認しましょう",
    "左の「素材」からテロップや効果音を足してみましょう",
    "できたら右上の「書き出し」で動画にします。迷ったら Ctrl+K でやりたいことを検索できます",
)

/** First-run guide: a strip that moves on by itself when the step has been done. */
@Composable
fun GuideBanner(state: AppState) {
    val step = state.guideStep
    if (step !in 1..guideSteps.size) return
    val p = state.project ?: return
    val base = remember(step) { p.items.count { it.kind !is ItemKind.Line } }
    LaunchedEffect(step, p, state.playing, state.showExport) {
        val done = when (step) {
            1 -> p.lines.isNotEmpty()
            2 -> state.playing
            3 -> p.items.count { it.kind !is ItemKind.Line } > base
            else -> state.showExport
        }
        if (done) { if (step == guideSteps.size) state.finishGuide() else state.guideStep = step + 1 }
    }
    Surface(color = MaterialTheme.colorScheme.tertiaryContainer, modifier = Modifier.fillMaxWidth()) {
        Row(Modifier.padding(horizontal = 16.dp, vertical = 4.dp), verticalAlignment = Alignment.CenterVertically) {
            Icon(Icons.Filled.TipsAndUpdates, null)
            Text("$step/${guideSteps.size}  ${guideSteps[step - 1]}", Modifier.weight(1f).padding(horizontal = 10.dp), style = MaterialTheme.typography.bodyMedium)
            TextButton(onClick = { if (step == guideSteps.size) state.finishGuide() else state.guideStep = step + 1 }) { Text(if (step == guideSteps.size) "完了" else "次へ") }
            TextButton(onClick = { state.finishGuide() }) { Text("ガイドを終える") }
        }
    }
}
