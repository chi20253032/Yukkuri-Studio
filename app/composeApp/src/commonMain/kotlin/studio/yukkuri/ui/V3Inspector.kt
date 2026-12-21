package studio.yukkuri.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectVerticalDragGestures
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.unit.dp
import studio.yukkuri.data.*

private fun pct(v: Float) = "${(v * 100).toInt()}%"
private fun sec(v: Float) = "${(v * 10).toInt() / 10.0} 秒"

@Composable
private fun Fold(title: String, active: Boolean, content: @Composable ColumnScope.() -> Unit) {
    var open by remember { mutableStateOf(active) }
    Surface(shape = RoundedCornerShape(16.dp), color = MaterialTheme.colorScheme.surfaceContainer) {
        Column(Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 2.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(title + if (active) " •" else "", Modifier.weight(1f), style = MaterialTheme.typography.titleSmall)
                IconButton(onClick = { open = !open }) { Icon(if (open) Icons.Filled.ExpandLess else Icons.Filled.ExpandMore, if (open) "閉じる" else "開く") }
            }
            if (open) Column(Modifier.padding(bottom = 10.dp), verticalArrangement = Arrangement.spacedBy(6.dp), content = content)
        }
    }
}

/** Optional settings shared by many items: sound processing, cutting out, text motion, accent. */
@Composable
fun ExtraEditor(state: AppState, p: Project, item: Item, draft: Item, onChange: (Item) -> Unit) {
    val x = draft.extra
    val set = { e: Extra -> onChange(draft.copy(extra = e)) }
    val k = draft.kind
    if (k is ItemKind.Line) AccentEditor(state, p, k, x.tune) { set(x.copy(tune = it)) }
    if (draft.hasSound) {
        val used = x.fadeIn > 0 || x.fadeOut > 0 || x.volumeTo != null || x.echo > 0 || x.phone > 0 || x.denoise > 0 || x.trim > 0 || x.limit
        Fold("音の加工", used) {
            LabeledSlider("フェードイン", x.fadeIn, 0f..10f, ::sec) { set(x.copy(fadeIn = it)) }
            LabeledSlider("フェードアウト", x.fadeOut, 0f..10f, ::sec) { set(x.copy(fadeOut = it)) }
            SwitchRow("音量を少しずつ変える", x.volumeTo != null) { set(x.copy(volumeTo = if (it) 0.3f else null)) }
            x.volumeTo?.let { v -> LabeledSlider("終わりの音量（はじめを100%として）", v, 0f..2f, ::pct) { set(x.copy(volumeTo = it)) } }
            LabeledSlider("エコー", x.echo, 0f..1f, ::pct) { set(x.copy(echo = it)) }
            LabeledSlider("電話の声", x.phone, 0f..1f, ::pct) { set(x.copy(phone = it)) }
            LabeledSlider("ノイズ軽減", x.denoise, 0f..1f, ::pct) { set(x.copy(denoise = it)) }
            if (k is ItemKind.Se) {
                NumberField("音の開始位置 (秒)", x.trim) { set(x.copy(trim = it.coerceAtLeast(0.0))) }
                SwitchRow("アイテムの長さで音を止める", x.limit) { set(x.copy(limit = it)) }
            }
            if (k is ItemKind.Bgm) NumberField("曲の開始位置 (秒)", x.trim) { set(x.copy(trim = it.coerceAtLeast(0.0))) }
        }
    }
    if (k is ItemKind.Video) OutlinedButton(onClick = { state.silenceFor = item.id }, modifier = Modifier.fillMaxWidth()) { Icon(Icons.Filled.ContentCut, null); Spacer(Modifier.width(6.dp)); Text("無音をカット…") }
    if (k is ItemKind.Image || k is ItemKind.Video) Fold("切り抜き・背景を透明に", x.crop.any { it > 0 } || x.chroma != null) {
        listOf("左を切る", "上を切る", "右を切る", "下を切る").forEachIndexed { i, l ->
            LabeledSlider(l, x.crop.getOrElse(i) { 0f }, 0f..0.95f, ::pct) { v -> set(x.copy(crop = List(4) { j -> if (j == i) v else x.crop.getOrElse(j) { 0f } })) }
        }
        SwitchRow("特定の色を透明にする", x.chroma != null, "グリーンバックの切り抜き") { set(x.copy(chroma = if (it) Chroma() else null)) }
        x.chroma?.let { c ->
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                listOf("緑" to Rgba(0, 255, 0), "青" to Rgba(0, 0, 255), "白" to Rgba(255, 255, 255), "黒" to Rgba(0, 0, 0)).forEach { (l, col) -> FilterChip(selected = c.color == col, onClick = { set(x.copy(chroma = c.copy(color = col))) }, label = { Text(l) }) }
            }
            ColorField("透明にする色", c.color) { set(x.copy(chroma = c.copy(color = it))) }
            LabeledSlider("近い色も消す", c.tolerance, 0f..1f, ::pct) { set(x.copy(chroma = c.copy(tolerance = it))) }
        }
    }
    if (k is ItemKind.Telop) EnumDropdown("文字の動き", x.textAnim, TextAnim.entries, { it.label }, { set(x.copy(textAnim = it)) })
}

/** Pitch and length of every mora, on top of the automatic intonation. */
@Composable
private fun AccentEditor(state: AppState, p: Project, line: ItemKind.Line, tune: List<MoraTune>, onChange: (List<MoraTune>) -> Unit) {
    val text = line.reading ?: line.text
    val engine = p.character(line.character)?.voice?.engine
    Fold("アクセント", tune.any { it != MoraTune() }) {
        if (engine == VoiceEngineKind.Bouyomi) {
            Text("棒読みちゃんの声はアクセントを変えられません（内蔵音声と VOICEVOX で使えます）。", style = MaterialTheme.typography.bodySmall)
            return@Fold
        }
        var moras by remember { mutableStateOf<List<Mora>>(emptyList()) }
        LaunchedEffect(text) { kotlinx.coroutines.delay(300); if (text.isNotBlank()) state.accent(text) { moras = it } }
        val cur by rememberUpdatedState(tune)
        fun change(i: Int, f: (MoraTune) -> MoraTune) = onChange(List(moras.size) { j -> cur.getOrElse(j) { MoraTune() }.let { if (j == i) f(it) else it } })
        Text("棒を上下にドラッグすると音の高さが変わります。下の ＋ − は長さです。", style = MaterialTheme.typography.bodySmall)
        Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(3.dp)) {
            moras.forEachIndexed { i, m ->
                val t = tune.getOrElse(i) { MoraTune() }
                if (m.pause) { Spacer(Modifier.width(12.dp)); return@forEachIndexed }
                Column(horizontalAlignment = Alignment.CenterHorizontally) {
                    Box(
                        Modifier.size(28.dp, 110.dp).clip(RoundedCornerShape(8.dp)).background(MaterialTheme.colorScheme.surfaceContainerHighest)
                            .pointerInput(i, moras.size) {
                                detectVerticalDragGestures { c, d -> c.consume(); change(i) { it.copy(pitch = (it.pitch - d / size.height * 16f).coerceIn(-12f, 12f)) } }
                            },
                        contentAlignment = Alignment.BottomCenter,
                    ) {
                        val h = ((m.pitch + t.pitch + 10f) / 20f).coerceIn(0.05f, 1f)
                        Box(Modifier.fillMaxWidth().fillMaxHeight(h).background(if (t.pitch != 0f) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.outline))
                    }
                    Text(m.kana, style = MaterialTheme.typography.labelMedium)
                    Text(if (t.len == 1f) " " else "${(t.len * 100).toInt()}", style = MaterialTheme.typography.labelSmall)
                    Row {
                        IconButton(onClick = { change(i) { it.copy(len = (it.len - 0.2f).coerceAtLeast(0.4f)) } }, modifier = Modifier.size(18.dp)) { Icon(Icons.Filled.Remove, "短く", Modifier.size(12.dp)) }
                        IconButton(onClick = { change(i) { it.copy(len = (it.len + 0.2f).coerceAtMost(3f)) } }, modifier = Modifier.size(18.dp)) { Icon(Icons.Filled.Add, "長く", Modifier.size(12.dp)) }
                    }
                }
            }
        }
        Row {
            TextButton(onClick = { state.listenLine(line, tune) }) { Icon(Icons.Filled.Hearing, null); Spacer(Modifier.width(6.dp)); Text("聞く") }
            TextButton(onClick = { onChange(emptyList()) }, enabled = tune.isNotEmpty()) { Text("自動に戻す") }
        }
    }
}

@Composable
fun ShapeEditor(k: ItemKind.Shape, onChange: (ItemKind.Shape) -> Unit) {
    EnumDropdown("種類", k.shape, ShapeKind.entries, { it.label }, { onChange(k.copy(shape = it)) })
    val hint = when (k.shape) {
        ShapeKind.Table -> "1行に1段、| で区切る（例: 速さ|速い|遅い）"
        ShapeKind.BarChart -> "1行に1本「名前=数字」（例: 夏=80）"
        ShapeKind.Bubble -> "吹き出しの文字"
        else -> null
    }
    if (hint != null) OutlinedTextField(k.text, { onChange(k.copy(text = it)) }, label = { Text("内容") }, supportingText = { Text(hint) }, minLines = 2, modifier = Modifier.fillMaxWidth())
    if (k.shape == ShapeKind.Countdown) Text("アイテムの長さ（秒）から 0 まで数えます。", style = MaterialTheme.typography.bodySmall)
    LabeledSlider("幅", k.w, 0.02f..1.2f, ::pct) { onChange(k.copy(w = it)) }
    LabeledSlider("高さ", k.h, 0.02f..1.2f, ::pct) { onChange(k.copy(h = it)) }
    LabeledSlider("X 位置", k.x, 0f..1f, ::pct) { onChange(k.copy(x = it)) }
    LabeledSlider("Y 位置", k.y, 0f..1f, ::pct) { onChange(k.copy(y = it)) }
    ColorField("線・文字の色", k.color) { onChange(k.copy(color = it)) }
    ColorField("塗りの色", k.fill) { onChange(k.copy(fill = it.copy(a = k.fill.a))) }
    LabeledSlider("塗りの濃さ", k.fill.a / 255f, 0f..1f, ::pct) { onChange(k.copy(fill = k.fill.copy(a = (it * 255).toInt()))) }
}

/** Group and label colour for the current selection. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun OrganizeRow(state: AppState, p: Project, many: Boolean) {
    val ids = state.selectedIds()
    val sel = p.items.filter { it.id in ids }
    Text("整理", style = MaterialTheme.typography.titleSmall)
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        ColorDots(sel.firstOrNull()?.extra?.color) { state.colorSelection(it) }
        TextButton(onClick = { state.colorSelection(null) }) { Text("色なし") }
    }
    FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        val grouped = sel.any { it.extra.group != null }
        if (many) OutlinedButton(onClick = { state.groupSelection() }) { Icon(Icons.Filled.Link, null, Modifier.size(18.dp)); Spacer(Modifier.width(4.dp)); Text("グループ化") }
        if (grouped) OutlinedButton(onClick = { state.ungroupSelection() }) { Icon(Icons.Filled.LinkOff, null, Modifier.size(18.dp)); Spacer(Modifier.width(4.dp)); Text("グループ解除") }
    }
}

/** Changes of an AI result as cards; each can be taken or left. */
@Composable
fun ChangeCards(state: AppState) {
    val n = state.aiHunks.size
    Row(verticalAlignment = Alignment.CenterVertically) {
        if (!state.showChanges) IconButton(onClick = { state.showChanges = true }) { Icon(Icons.Filled.OpenInFull, "大きく表示", Modifier.size(18.dp)) }
        Text("変更 $n 件（${state.aiAccepted.size} 件を採用）", Modifier.weight(1f), style = MaterialTheme.typography.labelLarge)
        TextButton(onClick = { state.aiAccepted = if (state.aiAccepted.size == n) emptySet() else state.aiHunks.indices.toSet() }) { Text(if (state.aiAccepted.size == n) "すべて外す" else "すべて選ぶ") }
    }
    state.aiHunks.forEachIndexed { i, h ->
        val on = i in state.aiAccepted
        Surface(
            onClick = { state.aiAccepted = if (on) state.aiAccepted - i else state.aiAccepted + i },
            shape = RoundedCornerShape(16.dp),
            color = if (on) MaterialTheme.colorScheme.surface else MaterialTheme.colorScheme.surfaceContainerHighest,
            modifier = Modifier.fillMaxWidth().padding(vertical = 3.dp),
        ) {
            Row(Modifier.padding(end = 10.dp, top = 4.dp, bottom = 6.dp)) {
                Checkbox(on, null, Modifier.padding(10.dp))
                Column(Modifier.weight(1f)) {
                    Text(h.reason.ifBlank { "台本 ${h.line} 行目" }, style = MaterialTheme.typography.titleSmall)
                    h.removed.filter { it.isNotBlank() }.take(8).forEach { Text("− $it", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.error) }
                    h.added.filter { it.isNotBlank() }.take(12).forEach { Text("＋ $it", style = MaterialTheme.typography.bodySmall, color = androidx.compose.ui.graphics.Color(0xFF2E7D32)) }
                    if (h.added.size > 12) Text("ほか ${h.added.size - 12} 行", style = MaterialTheme.typography.labelSmall)
                }
            }
        }
    }
}
