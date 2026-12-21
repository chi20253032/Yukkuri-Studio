package studio.yukkuri.ui

import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.*
import androidx.compose.material.icons.filled.*
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.key.*
import studio.yukkuri.data.*

/**
 * Everything that can be started from the command palette or a shortcut.
 * [keys]: default shortcuts separated by "|". [global]: also works while typing in a text field
 * (only for combinations with Ctrl / Alt or a function key).
 */
class EditorCommand(
    val id: String,
    val label: String,
    val keys: String = "",
    val icon: ImageVector = Icons.Filled.Bolt,
    val global: Boolean = false,
    val search: String = "",
    val desktopOnly: Boolean = false,
    val action: (AppState) -> Unit,
)

private fun AppState.step(dt: Double) = seek((time + dt).coerceAtLeast(0.0))
private fun AppState.frame() = 1.0 / (project?.settings?.fps ?: 60).coerceAtLeast(1)
private fun AppState.edge(forward: Boolean) {
    val pts = project?.snapPoints(emptySet())?.distinct() ?: return
    (if (forward) pts.firstOrNull { it > time + 1e-3 } else pts.lastOrNull { it < time - 1e-3 })?.let { seek(it) }
}
private fun AppState.line(forward: Boolean) {
    val l = project?.lines ?: return
    val x = if (forward) l.firstOrNull { it.start > time + 0.02 } else l.lastOrNull { it.end < time - 0.02 || it.start < time - 0.3 }
    x?.let { select(it.id); seek(it.start + 0.01) }
}

val editorCommands: List<EditorCommand> = listOf(
    EditorCommand("palette", "コマンドを探す", "Ctrl+K", Icons.Filled.Search, global = true) { it.showPalette = true },
    // playback
    EditorCommand("play", "再生 / 停止", "Space", Icons.Filled.PlayArrow) { it.togglePlay() },
    EditorCommand("play_typing", "再生 / 停止（入力中も）", "F5|Ctrl+Space", Icons.Filled.PlayArrow, global = true) { it.togglePlay() },
    EditorCommand("pause", "停止", "K", Icons.Filled.Pause) { it.stop() },
    EditorCommand("play_on", "再生", "L", Icons.Filled.PlayArrow) { if (!it.playing) it.play() },
    EditorCommand("back2", "2秒戻る", "J", Icons.Filled.Replay) { it.stop(); it.step(-2.0) },
    EditorCommand("prev_frame", "1フレーム戻る", "Left", Icons.Filled.FastRewind) { it.step(-it.frame()) },
    EditorCommand("next_frame", "1フレーム進む", "Right", Icons.Filled.FastForward) { it.step(it.frame()) },
    EditorCommand("prev_second", "1秒戻る", "Shift+Left", Icons.Filled.FastRewind) { it.step(-1.0) },
    EditorCommand("next_second", "1秒進む", "Shift+Right", Icons.Filled.FastForward) { it.step(1.0) },
    EditorCommand("prev_edge", "前の区切りへ", "Up", Icons.Filled.SkipPrevious) { it.edge(false) },
    EditorCommand("next_edge", "次の区切りへ", "Down", Icons.Filled.SkipNext) { it.edge(true) },
    EditorCommand("prev_line", "前のセリフへ", "PageUp", Icons.Filled.SkipPrevious) { it.line(false) },
    EditorCommand("next_line", "次のセリフへ", "PageDown", Icons.Filled.SkipNext) { it.line(true) },
    EditorCommand("home", "先頭へ", "Home", Icons.Filled.SkipPrevious) { it.seek(0.0) },
    EditorCommand("end", "末尾へ", "End", Icons.Filled.SkipNext) { s -> s.project?.let { s.seek(it.duration) } },
    // editing
    EditorCommand("undo", "元に戻す", "Ctrl+Z", Icons.AutoMirrored.Filled.Undo, global = true) { it.undo() },
    EditorCommand("redo", "やり直す", "Ctrl+Y|Ctrl+Shift+Z", Icons.AutoMirrored.Filled.Redo, global = true) { it.redo() },
    EditorCommand("history", "作業の履歴", "Ctrl+Shift+H", Icons.Filled.History, global = true) { it.showHistory = true },
    EditorCommand("copy", "コピー", "Ctrl+C", Icons.Filled.ContentCopy) { it.copySelection() },
    EditorCommand("cut", "切り取り", "Ctrl+X", Icons.Filled.ContentCut) { it.copySelection(cut = true) },
    EditorCommand("paste", "貼り付け", "Ctrl+V", Icons.Filled.ContentPaste) { it.paste() },
    EditorCommand("duplicate", "複製", "Ctrl+D", Icons.Filled.CopyAll) { it.duplicateSelection() },
    EditorCommand("select_all", "すべて選択", "Ctrl+A", Icons.Filled.SelectAll) { it.selectAll() },
    EditorCommand("deselect", "選択解除", "Escape", Icons.Filled.Deselect) { it.select(null) },
    EditorCommand("split", "再生位置で分割", "S", Icons.Filled.ContentCut) { it.splitAtPlayhead() },
    EditorCommand("delete", "削除", "Delete|Backspace", Icons.Filled.Delete) { it.deleteByMode() },
    EditorCommand("delete_typing", "選択中のアイテムを削除（入力中も）", "Ctrl+Delete", Icons.Filled.Delete, global = true) { it.deleteSelected() },
    EditorCommand("ripple_delete", "詰めて削除", "Shift+Delete|Shift+Backspace", Icons.Filled.DeleteSweep) { it.rippleDelete() },
    EditorCommand("ripple", "削除したら詰める オン/オフ", "R", Icons.Filled.Compress, search = "リップル") { it.toggleRipple() },
    EditorCommand("group", "グループ化", "Ctrl+Shift+G", Icons.Filled.Link) { it.groupSelection() },
    EditorCommand("ungroup", "グループ解除", "Ctrl+Shift+U", Icons.Filled.LinkOff) { it.ungroupSelection() },
    EditorCommand("snap", "スナップ オン/オフ", "N", Icons.Filled.Adjust) { it.snapEnabled = !it.snapEnabled; it.toast(if (it.snapEnabled) "スナップ: オン" else "スナップ: オフ") },
    EditorCommand("zoom_in", "タイムラインを拡大", "+", Icons.Filled.ZoomIn) { it.tlZoom = (it.tlZoom * 1.4f).coerceAtMost(800f) },
    EditorCommand("zoom_out", "タイムラインを縮小", "-", Icons.Filled.ZoomOut) { it.tlZoom = (it.tlZoom / 1.4f).coerceAtLeast(8f) },
    EditorCommand("marker", "マーカーを付ける", "Shift+M", Icons.Filled.Bookmark, search = "メモ") { it.addMarker() },
    EditorCommand("scene", "シーン（章）を追加", "M", Icons.Filled.ViewCarousel, search = "チャプター 場面転換") {
        it.addItem(it.newItemAt(ItemKind.Scene("シーン"), Layers.SCENE, 2.2).copy(animIn = Anim.None, animOut = Anim.None))
    },
    EditorCommand("telop", "テロップを追加", "T", Icons.Filled.Title, search = "文字 見出し") { it.addItem(it.newItemAt(ItemKind.Telop("テロップ"), Layers.TELOP).copy(animIn = Anim.Pop)) },
    EditorCommand("sounds", "内蔵の効果音・BGM", "", Icons.Filled.LibraryMusic, search = "SE 音楽") { it.showSounds = true },
    EditorCommand("mic", "マイクで録音", "", Icons.Filled.Mic, desktopOnly = true, search = "声 マイク") { it.showMic = true },
    EditorCommand("library", "素材ライブラリ", "Ctrl+L", Icons.Filled.PhotoLibrary, global = true) { it.showLibrary = true },
    EditorCommand("record", "画面を録画", "", Icons.Filled.FiberManualRecord, desktopOnly = true) { it.showRecorder = true },
    EditorCommand("expressions", "表情を自動で付ける", "", Icons.Filled.EmojiEmotions) { it.autoExpressions(overwrite = false) },
    // script
    EditorCommand("script_view", "台本ビュー", "Ctrl+B", Icons.AutoMirrored.Filled.ViewList, global = true, search = "セリフ 一覧 並べ替え") { it.showScriptView = true },
    EditorCommand("lint", "台本チェック", "", Icons.Filled.Spellcheck, search = "確認 読み間違い") { it.runLint() },
    EditorCommand("import", "台本の取り込み", "", Icons.Filled.FileOpen, search = "テキスト CSV SRT インポート") { it.showImport = true },
    EditorCommand("replace", "一括置換", "Ctrl+H", Icons.Filled.FindReplace, global = true) { it.showReplace = true },
    EditorCommand("code", "YKScript（コード）", "", Icons.Filled.Code) { it.showScript = true },
    EditorCommand("subtitle_templates", "字幕テンプレート", "", Icons.Filled.Subtitles) { it.showTemplates = true },
    // AI
    EditorCommand("ai", "AI パネルを開く / 閉じる", "", Icons.Filled.AutoAwesome) { it.aiOpen = !it.aiOpen },
    EditorCommand("ai_generate", "AIで動画を生成", "Ctrl+G", Icons.Filled.AutoAwesome, global = true) { it.showAiGenerate = true },
    EditorCommand("ai_direct", "AIで一本まるごと演出", "", Icons.Filled.TheaterComedy, search = "監督 効果音 テロップ") { it.aiAsk = "direct" },
    EditorCommand("ai_opening", "AIに冒頭の案を3つ出してもらう", "", Icons.Filled.FormatListNumbered) { it.aiAsk = "opening" },
    EditorCommand("ai_ending", "AIにオチの案を3つ出してもらう", "", Icons.Filled.FormatListNumbered) { it.aiAsk = "ending" },
    EditorCommand("ai_review", "AIレビュー", "", Icons.Filled.RateReview, search = "感想 改善点") { it.aiReview() },
    EditorCommand("ai_rewrite", "選択範囲をAIで書き換え", "", Icons.Filled.EditNote) { it.showAiRewrite = true },
    EditorCommand("youtube", "YouTube 投稿素材", "", Icons.Filled.Description, search = "タイトル 概要欄 タグ") { it.showYoutube = true },
    // project
    EditorCommand("save", "保存", "Ctrl+S", Icons.Filled.Save, global = true) { it.save() },
    EditorCommand("save_as", "名前を付けて保存", "Ctrl+Shift+S", Icons.Filled.SaveAs, global = true) { it.save(true) },
    EditorCommand("package", "素材ごと1つのファイルに保存", "", Icons.Filled.Inventory2, search = "一式 まとめる") { it.savePackage() },
    EditorCommand("save_template", "テンプレートとして保存", "", Icons.Filled.DashboardCustomize) { it.showSaveTemplate = true },
    EditorCommand("project_settings", "動画設定", "", Icons.Filled.Tune, search = "解像度 字幕 フレームレート") { it.showProjectSettings = true },
    EditorCommand("thumbnail", "サムネイル作成", "", Icons.Filled.Photo) { it.showThumbnail = true },
    EditorCommand("export", "書き出し", "Ctrl+E", Icons.Filled.Movie, global = true, search = "GIF 音声 エクスポート") { it.showExport = true },
    EditorCommand("bundle", "投稿用にまとめて書き出し", "", Icons.Filled.FolderZip, search = "一括 字幕 チャプター") { it.showBundle = true },
    EditorCommand("queue", "書き出しキュー", "", Icons.Filled.Queue) { it.showQueue = true },
    EditorCommand("settings", "設定", "", Icons.Filled.Settings) { it.showSettings = true },
    EditorCommand("shortcuts", "ショートカットの一覧と変更", "F1", Icons.Filled.Keyboard, global = true) { it.showShortcuts = true },
    EditorCommand("guide", "はじめてガイドをもう一度見る", "", Icons.AutoMirrored.Filled.Help) { it.guideStep = 1 },
)

private val keyNames: Map<Key, String> = buildMap {
    val letters = listOf(
        Key.A, Key.B, Key.C, Key.D, Key.E, Key.F, Key.G, Key.H, Key.I, Key.J, Key.K, Key.L, Key.M,
        Key.N, Key.O, Key.P, Key.Q, Key.R, Key.S, Key.T, Key.U, Key.V, Key.W, Key.X, Key.Y, Key.Z,
    )
    letters.forEachIndexed { i, k -> put(k, ('A' + i).toString()) }
    listOf(Key.Zero, Key.One, Key.Two, Key.Three, Key.Four, Key.Five, Key.Six, Key.Seven, Key.Eight, Key.Nine).forEachIndexed { i, k -> put(k, "$i") }
    listOf(Key.F1, Key.F2, Key.F3, Key.F4, Key.F5, Key.F6, Key.F7, Key.F8, Key.F9, Key.F10, Key.F11, Key.F12).forEachIndexed { i, k -> put(k, "F${i + 1}") }
    put(Key.Spacebar, "Space"); put(Key.Delete, "Delete"); put(Key.Backspace, "Backspace"); put(Key.Escape, "Escape")
    put(Key.DirectionLeft, "Left"); put(Key.DirectionRight, "Right"); put(Key.DirectionUp, "Up"); put(Key.DirectionDown, "Down")
    put(Key.MoveHome, "Home"); put(Key.MoveEnd, "End"); put(Key.PageUp, "PageUp"); put(Key.PageDown, "PageDown")
    put(Key.Equals, "+"); put(Key.Plus, "+"); put(Key.NumPadAdd, "+"); put(Key.Minus, "-"); put(Key.NumPadSubtract, "-")
    put(Key.Comma, ","); put(Key.Period, "."); put(Key.Slash, "/"); put(Key.Enter, "Enter")
}

/** "Ctrl+Shift+Z" for a key press; null for keys that can't be shortcuts. */
fun shortcutName(e: KeyEvent): String? {
    val k = keyNames[e.key] ?: return null
    return buildString {
        if (e.isCtrlPressed || e.isMetaPressed) append("Ctrl+")
        if (e.isAltPressed) append("Alt+")
        // + is often typed with Shift
        if (e.isShiftPressed && k != "+" && k != "-") append("Shift+")
        append(k)
    }
}

private val pretty = mapOf("Left" to "←", "Right" to "→", "Up" to "↑", "Down" to "↓", "Escape" to "Esc")
fun prettyShortcut(keys: String): String = keys.split('|').filter { it.isNotEmpty() }
    .joinToString(" / ") { k -> k.substringBeforeLast('+', "").let { m -> if (m.isEmpty() || k == "+") k.let { pretty[it] ?: it } else "$m+" + k.substringAfterLast('+').let { pretty[it] ?: it } } }

fun AppState.keysOf(c: EditorCommand): String = config.shortcuts[c.id] ?: c.keys

private fun worksWhileTyping(k: String) = k.startsWith("Ctrl+") || k.startsWith("Alt+") || Regex("""(Shift\+)?F\d+""").matches(k)

/** Runs the command bound to a key press. [typing]: a text field may have the focus. */
fun AppState.handleShortcut(e: KeyEvent, typing: Boolean): Boolean {
    if (e.type != KeyEventType.KeyDown) return false
    val k = shortcutName(e) ?: return false
    if (typing && !worksWhileTyping(k)) return false
    val c = editorCommands.firstOrNull { (!typing || it.global) && k in keysOf(it).split('|') } ?: return false
    c.action(this)
    return true
}
