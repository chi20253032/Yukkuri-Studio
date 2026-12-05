package studio.yukkuri.ui

import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext
import studio.yukkuri.data.*

/** Hosts every v2.0 dialog so EditorScreen only needs one call. */
@Composable
fun V2Dialogs(state: AppState) {
    if (state.showLibrary) LibraryDialog(state) { state.showLibrary = false }
    if (state.showThumbnail) ThumbnailDialog(state) { state.showThumbnail = false }
    if (state.showQueue) QueueDialog(state) { state.showQueue = false }
    if (state.showAiGenerate) AiGenerateDialog(state) { state.showAiGenerate = false }
    if (state.showAiRewrite) AiRewriteDialog(state) { state.showAiRewrite = false }
    if (state.showYoutube) YoutubeDialog(state) { state.showYoutube = false }
    if (state.showTemplates) TemplatesDialog(state) { state.showTemplates = false }
    if (state.showShortcuts) ShortcutsDialog { state.showShortcuts = false }
}

// ---------------- asset library ----------------
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun LibraryDialog(state: AppState, onClose: () -> Unit) {
    var kind by remember { mutableStateOf("") }
    var query by remember { mutableStateOf("") }
    var result by remember { mutableStateOf<LibraryResult?>(null) }
    var dirs by remember { mutableStateOf(state.config.libraryDirs) }
    var tagging by remember { mutableStateOf<Asset?>(null) }
    LaunchedEffect(kind, query, dirs) {
        delay(200)
        state.scanLibrary(kind, query) { result = it }
    }
    AlertDialog(
        onDismissRequest = onClose,
        icon = { Icon(Icons.Filled.PhotoLibrary, null) },
        title = { Text("素材ライブラリ") },
        text = {
            Column(Modifier.widthIn(min = 320.dp, max = 760.dp).fillMaxWidth().heightIn(max = 600.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedTextField(query, { query = it }, leadingIcon = { Icon(Icons.Filled.Search, null) }, placeholder = { Text("ファイル名・タグで検索") }, singleLine = true, modifier = Modifier.fillMaxWidth())
                Row(Modifier.horizontalScrollCompat(), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    listOf("" to "すべて", "image" to "画像", "video" to "動画", "audio" to "効果音", "bgm" to "BGM").forEach { (k, l) ->
                        FilterChip(selected = kind == k, onClick = { kind = k }, label = { Text(l) })
                    }
                }
                result?.tags?.takeIf { it.isNotEmpty() }?.let { tags ->
                    Row(Modifier.horizontalScrollCompat(), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                        tags.take(30).forEach { t -> SuggestionChip(onClick = { query = t }, label = { Text("#$t") }) }
                    }
                }
                val list = result?.assets.orEmpty()
                if (dirs.isEmpty() && list.isEmpty()) {
                    Text("素材フォルダを登録すると、中の画像・動画・音声をまとめて検索できます。フォルダ名が自動でタグになります。", color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
                LazyVerticalGrid(GridCells.Adaptive(150.dp), Modifier.weight(1f, fill = false).heightIn(max = 380.dp), horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    items(list, key = { it.path }) { a -> AssetCard(state, a, onInsert = { state.insertAsset(a); state.toast("「${a.name}」を追加しました") }, onTag = { tagging = a }) }
                }
                Text("${list.size} 件 / 全 ${result?.total ?: 0} 件", style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                HorizontalDivider()
                Text("素材フォルダ", style = MaterialTheme.typography.titleSmall)
                dirs.forEach { d ->
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Icon(Icons.Filled.Folder, null, Modifier.size(18.dp))
                        Text(d, Modifier.weight(1f).padding(horizontal = 8.dp), maxLines = 1, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.bodySmall)
                        IconButton(onClick = { dirs = dirs - d; state.setLibraryDirs(dirs) }) { Icon(Icons.Filled.Close, "削除") }
                    }
                }
                TextButton(onClick = {
                    state.launch { state.platform.pickDirectory("素材フォルダを選択")?.let { if (it !in dirs) { dirs = dirs + it; state.setLibraryDirs(dirs) } } }
                }) { Icon(Icons.Filled.CreateNewFolder, null); Spacer(Modifier.width(6.dp)); Text("フォルダを追加") }
            }
        },
        confirmButton = { TextButton(onClick = onClose) { Text("閉じる") } },
    )
    tagging?.let { a ->
        var text by remember(a.path) { mutableStateOf(a.tags.joinToString(" ")) }
        AlertDialog(
            onDismissRequest = { tagging = null },
            title = { Text("タグを編集") },
            text = { OutlinedTextField(text, { text = it }, label = { Text("スペース区切り") }, singleLine = true) },
            confirmButton = {
                Button(onClick = {
                    state.tagAsset(a.path, text.split(' ', '　', ',').filter { it.isNotBlank() })
                    tagging = null
                    state.scanLibrary(kind, query) { result = it }
                }) { Text("保存") }
            },
            dismissButton = { TextButton(onClick = { tagging = null }) { Text("キャンセル") } },
        )
    }
}

@Composable
private fun AssetCard(state: AppState, a: Asset, onInsert: () -> Unit, onTag: () -> Unit) {
    var thumb by remember(a.path) { mutableStateOf<ImageBitmap?>(null) }
    LaunchedEffect(a.path) {
        if (a.kind == "image") thumb = withContext(Dispatchers.Default) { state.platform.loadImage(a.path) }
    }
    ElevatedCard(onClick = onInsert, shape = RoundedCornerShape(16.dp)) {
        Box(Modifier.fillMaxWidth().aspectRatio(16f / 9f).background(MaterialTheme.colorScheme.surfaceContainerHighest), contentAlignment = Alignment.Center) {
            val t = thumb
            if (t != null) Image(t, a.name, contentScale = ContentScale.Crop, modifier = Modifier.fillMaxSize())
            else Icon(
                when (a.kind) { "video" -> Icons.Filled.Movie; "audio" -> Icons.Filled.GraphicEq; "bgm" -> Icons.Filled.MusicNote; else -> Icons.Filled.Image },
                null, Modifier.size(36.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        Row(Modifier.padding(start = 10.dp), verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f)) {
                Text(a.name, maxLines = 1, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.labelLarge)
                if (a.tags.isNotEmpty()) Text(a.tags.joinToString(" ") { "#$it" }, maxLines = 1, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.primary)
            }
            IconButton(onClick = onTag) { Icon(Icons.Filled.Sell, "タグ", Modifier.size(18.dp)) }
        }
    }
}

// ---------------- thumbnail ----------------
@Composable
fun ThumbnailDialog(state: AppState, onClose: () -> Unit) {
    val p = state.project ?: return
    var spec by remember { mutableStateOf<ThumbSpec?>(null) }
    var img by remember { mutableStateOf<ImageBitmap?>(null) }
    LaunchedEffect(Unit) { state.loadThumbnail { spec = it } }
    val previewPath = remember { state.platform.dataDir().trimEnd('/', '\\') + "/thumb_preview.png" }
    LaunchedEffect(spec) {
        val s = spec ?: return@LaunchedEffect
        delay(250)
        state.renderThumbnail(s, previewPath, 640, 360) { path -> img = state.platform.loadImage(path) }
    }
    AlertDialog(
        onDismissRequest = onClose,
        icon = { Icon(Icons.Filled.Photo, null) },
        title = { Text("サムネイル作成") },
        text = {
            val s = spec
            if (s == null) { LoadingIndicatorCompat(); return@AlertDialog }
            Column(Modifier.widthIn(max = 640.dp).fillMaxWidth().verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Box(Modifier.fillMaxWidth().aspectRatio(16f / 9f).clip(RoundedCornerShape(12.dp)).background(MaterialTheme.colorScheme.surfaceContainerHighest), contentAlignment = Alignment.Center) {
                    img?.let { Image(it, "サムネイル", Modifier.fillMaxSize(), contentScale = ContentScale.Fit) } ?: LoadingIndicatorCompat()
                }
                OutlinedTextField(s.title, { spec = s.copy(title = it) }, label = { Text("タイトル（改行可）") }, modifier = Modifier.fillMaxWidth(), minLines = 2)
                OutlinedTextField(s.sub, { spec = s.copy(sub = it) }, label = { Text("サブ文言（帯）") }, singleLine = true, modifier = Modifier.fillMaxWidth())
                LabeledSlider("背景の時刻", s.t.toFloat(), 0f..p.duration.toFloat().coerceAtLeast(0.1f), { formatTime(it.toDouble()) }) { spec = s.copy(t = it.toDouble()) }
                EnumDropdown("配置", s.layout, listOf("left", "right", "center"), { mapOf("left" to "文字左・キャラ右", "right" to "文字右・キャラ左", "center" to "中央")[it] ?: it }, { spec = s.copy(layout = it) })
                EnumDropdown("表情", s.expression, Expression.entries.toList(), { it.label }, { spec = s.copy(expression = it) })
                Text("キャラクター", style = MaterialTheme.typography.labelLarge)
                Row(Modifier.horizontalScrollCompat(), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    p.characters.forEach { c ->
                        FilterChip(selected = c.id in s.characters, onClick = {
                            spec = s.copy(characters = if (c.id in s.characters) s.characters - c.id else s.characters + c.id)
                        }, label = { Text(c.name) })
                    }
                }
                LabeledSlider("背景を暗く", s.darken, 0f..0.9f, { "${(it * 100).toInt()}%" }) { spec = s.copy(darken = it) }
                LabeledSlider("文字の傾き", s.tilt, -15f..15f, { "${it.toInt()}°" }) { spec = s.copy(tilt = it) }
                ColorField("文字色", s.titleColor) { spec = s.copy(titleColor = it) }
                ColorField("帯の色", s.subBand) { spec = s.copy(subBand = it) }
            }
        },
        confirmButton = {
            Button(onClick = {
                val s = spec ?: return@Button
                state.saveThumbnailSpec(s)
                state.launch {
                    state.platform.pickSave("サムネイルを保存", p.name + "_thumbnail.png", "png")?.let { path ->
                        state.renderThumbnail(s, path, 1280, 720) { state.toast("サムネイルを保存しました: $it"); state.platform.reveal(it) }
                    }
                }
            }, enabled = spec != null) { Text("PNG で保存 (1280×720)") }
        },
        dismissButton = { TextButton(onClick = { spec?.let { state.saveThumbnailSpec(it) }; onClose() }) { Text("閉じる") } },
    )
}

// ---------------- export queue ----------------
@Composable
fun QueueDialog(state: AppState, onClose: () -> Unit) {
    LaunchedEffect(Unit) { state.pollQueue() }
    AlertDialog(
        onDismissRequest = onClose,
        icon = { Icon(Icons.Filled.Queue, null) },
        title = { Text("書き出しキュー") },
        text = {
            Column(Modifier.widthIn(max = 560.dp).fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                if (state.exportJobs.isEmpty()) Text("キューは空です。書き出しダイアログの「キューに追加」で、編集を続けながら裏で書き出せます。", color = MaterialTheme.colorScheme.onSurfaceVariant)
                LazyColumn(Modifier.heightIn(max = 420.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    items(state.exportJobs, key = { it.id }) { j ->
                        OutlinedCard(shape = RoundedCornerShape(16.dp)) {
                            Column(Modifier.padding(12.dp)) {
                                Row(verticalAlignment = Alignment.CenterVertically) {
                                    Icon(if (j.vertical) Icons.Filled.StayCurrentPortrait else Icons.Filled.Movie, null, Modifier.size(20.dp))
                                    Spacer(Modifier.width(8.dp))
                                    Text(j.name, Modifier.weight(1f), maxLines = 1, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.titleSmall)
                                    Text(
                                        when (j.status) { "waiting" -> "待機中"; "running" -> "書き出し中"; "done" -> "完了"; "canceled" -> "キャンセル"; else -> "エラー" },
                                        style = MaterialTheme.typography.labelMedium,
                                        color = if (j.status == "error") MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.primary,
                                    )
                                }
                                if (j.status == "running") {
                                    val prog = if (j.total > 0) j.done.toFloat() / j.total else 0f
                                    LinearProgressIndicator(progress = { prog }, modifier = Modifier.fillMaxWidth().padding(top = 8.dp))
                                    Text("${(prog * 100).toInt()}%", style = MaterialTheme.typography.labelSmall)
                                }
                                j.error?.let { if (j.status == "error") Text(it, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodySmall) }
                                Row {
                                    Spacer(Modifier.weight(1f))
                                    if (j.status == "waiting" || j.status == "running") TextButton(onClick = { state.cancelQueued(j.id) }) { Text("キャンセル") }
                                    if (j.status == "done") TextButton(onClick = { state.platform.reveal(j.path) }) { Text("フォルダを開く") }
                                }
                            }
                        }
                    }
                }
            }
        },
        confirmButton = { TextButton(onClick = onClose) { Text("閉じる") } },
        dismissButton = { if (state.exportJobs.any { it.status !in listOf("waiting", "running") }) TextButton(onClick = { state.clearQueue() }) { Text("完了分を消す") } },
    )
}

// ---------------- AI 2.0 ----------------
@Composable
fun AiGenerateDialog(state: AppState, onClose: () -> Unit) {
    var theme by remember { mutableStateOf("") }
    var minutes by remember { mutableStateOf(3f) }
    var tone by remember { mutableStateOf("解説") }
    var polish by remember { mutableStateOf(false) }
    AlertDialog(
        onDismissRequest = onClose,
        icon = { Icon(Icons.Filled.AutoAwesome, null) },
        title = { Text("テーマから動画を生成") },
        text = {
            Column(Modifier.widthIn(max = 520.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                OutlinedTextField(theme, { theme = it }, label = { Text("テーマ") }, placeholder = { Text("例: ブラックホールの不思議") }, modifier = Modifier.fillMaxWidth())
                LabeledSlider("長さ", minutes, 1f..15f, { "約 ${it.toInt()} 分" }) { minutes = it }
                Row(Modifier.horizontalScrollCompat(), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    listOf("解説", "雑談", "ニュース", "ゲーム実況", "歴史", "ホラー").forEach { t -> FilterChip(selected = tone == t, onClick = { tone = t }, label = { Text(t) }) }
                }
                Row(verticalAlignment = Alignment.CenterVertically) { Switch(polish, { polish = it }); Spacer(Modifier.width(8.dp)); Text("推敲して仕上げる（時間がかかります）") }
                Text("シーン・テロップ・エフェクト・表情まで入った台本を作り、プレビューで確認してから適用できます。", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                if (state.config.ai.apiKey.isBlank()) Text("⚠ 設定 → AI で API キーを設定してください", color = MaterialTheme.colorScheme.error)
            }
        },
        confirmButton = { Button(onClick = { state.aiGenerate(theme.trim(), minutes.toInt().toDouble(), tone, polish); onClose() }, enabled = theme.isNotBlank() && !state.aiThinking) { Text("生成する") } },
        dismissButton = { TextButton(onClick = onClose) { Text("キャンセル") } },
    )
}

@Composable
fun AiRewriteDialog(state: AppState, onClose: () -> Unit) {
    var text by remember { mutableStateOf("") }
    val n = state.selectedIds().size
    AlertDialog(
        onDismissRequest = onClose,
        icon = { Icon(Icons.Filled.EditNote, null) },
        title = { Text("選択範囲を AI で書き換え") },
        text = {
            Column(Modifier.widthIn(max = 520.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                Text(if (n == 0) "タイムラインで書き換えたいセリフを選んでください（Ctrl/Shift+クリック・長押しで複数選択）" else "$n 件を選択中。ほかの部分はそのまま残ります。")
                Row(Modifier.horizontalScrollCompat(), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    listOf("もっと面白く", "短くテンポよく", "わかりやすく", "ツッコミを増やす", "丁寧な口調に").forEach { t -> SuggestionChip(onClick = { text = t }, label = { Text(t) }) }
                }
                OutlinedTextField(text, { text = it }, label = { Text("どう直すか") }, modifier = Modifier.fillMaxWidth())
            }
        },
        confirmButton = { Button(onClick = { state.aiRewrite(text.trim()); onClose() }, enabled = n > 0 && text.isNotBlank() && !state.aiThinking) { Text("書き換える") } },
        dismissButton = { TextButton(onClick = onClose) { Text("キャンセル") } },
    )
}

@Composable
fun YoutubeDialog(state: AppState, onClose: () -> Unit) {
    var kit by remember { mutableStateOf<YoutubeKit?>(null) }
    LaunchedEffect(Unit) { state.aiYoutube { kit = it } }
    AlertDialog(
        onDismissRequest = onClose,
        icon = { Icon(Icons.Filled.Description, null) },
        title = { Text("YouTube 投稿素材") },
        text = {
            val k = kit
            if (k == null) {
                Column(horizontalAlignment = Alignment.CenterHorizontally) { LoadingIndicatorCompat(); Text("台本からタイトル・概要欄・タグを作っています…") }
                return@AlertDialog
            }
            Column(Modifier.widthIn(max = 620.dp).verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                Text("タイトル案", style = MaterialTheme.typography.titleSmall)
                k.titles.forEach { t -> CopyRow(state, t) }
                Text("概要欄（チャプター付き）", style = MaterialTheme.typography.titleSmall)
                CopyRow(state, k.description)
                Text("タグ", style = MaterialTheme.typography.titleSmall)
                CopyRow(state, k.tags.joinToString(", "))
                Text("サムネ文言", style = MaterialTheme.typography.titleSmall)
                k.thumbTexts.forEach { t -> CopyRow(state, t) }
            }
        },
        confirmButton = { TextButton(onClick = onClose) { Text("閉じる") } },
        dismissButton = { TextButton(onClick = { kit = null; state.aiYoutube { kit = it } }) { Text("作り直す") } },
    )
}

@Composable
private fun CopyRow(state: AppState, text: String) {
    Surface(shape = RoundedCornerShape(12.dp), color = MaterialTheme.colorScheme.surfaceContainerHigh, modifier = Modifier.fillMaxWidth()) {
        Row(Modifier.padding(start = 12.dp), verticalAlignment = Alignment.CenterVertically) {
            Text(text, Modifier.weight(1f).padding(vertical = 8.dp), style = MaterialTheme.typography.bodyMedium)
            IconButton(onClick = { state.platform.copyText(text); state.toast("コピーしました") }) { Icon(Icons.Filled.ContentCopy, "コピー", Modifier.size(18.dp)) }
        }
    }
}

// ---------------- subtitle templates ----------------
@Composable
fun TemplatesDialog(state: AppState, onClose: () -> Unit) {
    var list by remember { mutableStateOf<Map<String, SubtitleStyle>>(emptyMap()) }
    var name by remember { mutableStateOf("") }
    LaunchedEffect(Unit) { state.templates { list = it } }
    AlertDialog(
        onDismissRequest = onClose,
        icon = { Icon(Icons.Filled.Subtitles, null) },
        title = { Text("字幕テンプレート") },
        text = {
            Column(Modifier.widthIn(max = 480.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text("今の字幕スタイル（フォント・色・縁取り・位置）を保存して、別のプロジェクトでも使えます。", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                Row(verticalAlignment = Alignment.CenterVertically) {
                    OutlinedTextField(name, { name = it }, label = { Text("名前") }, singleLine = true, modifier = Modifier.weight(1f))
                    Spacer(Modifier.width(8.dp))
                    Button(onClick = { state.templateCmd(name, "template_save") { list = it }; name = "" }, enabled = name.isNotBlank()) { Text("保存") }
                }
                if (list.isEmpty()) Text("まだテンプレートがありません", color = MaterialTheme.colorScheme.onSurfaceVariant)
                list.keys.sorted().forEach { n ->
                    ListItem(
                        headlineContent = { Text(n) },
                        trailingContent = {
                            Row {
                                TextButton(onClick = { state.templateCmd(n, "template_apply") { list = it } }) { Text("適用") }
                                IconButton(onClick = { state.templateCmd(n, "template_delete") { list = it } }) { Icon(Icons.Filled.Delete, "削除") }
                            }
                        },
                    )
                }
            }
        },
        confirmButton = { TextButton(onClick = onClose) { Text("閉じる") } },
    )
}

// ---------------- shortcuts ----------------
@Composable
fun ShortcutsDialog(onClose: () -> Unit) {
    val rows = listOf(
        "Space" to "再生 / 停止", "J / K / L" to "2秒戻る / 停止 / 再生", "← →" to "1フレーム移動（Shift で1秒）", "↑ ↓" to "前 / 次の区切りへ",
        "Home / End" to "先頭 / 末尾", "S" to "再生位置で分割", "M" to "シーン（章）マーカーを追加", "N" to "スナップ オン/オフ",
        "Delete" to "削除", "Shift+Delete" to "詰めて削除（リップル）", "Ctrl+C / X / V" to "コピー / 切り取り / 貼り付け", "Ctrl+D" to "複製",
        "Ctrl+A" to "すべて選択", "Ctrl/Shift+クリック" to "複数選択（タッチは長押し）", "Alt+ドラッグ" to "スナップを一時的に無効", "Esc" to "選択解除",
        "Ctrl+Z / Ctrl+Y" to "元に戻す / やり直す", "Ctrl+S" to "保存", "Ctrl+E" to "書き出し", "Ctrl+G" to "AI で動画を生成", "Ctrl+L" to "素材ライブラリ",
        "+ / -" to "タイムライン拡大 / 縮小", "F1" to "この一覧",
    )
    AlertDialog(
        onDismissRequest = onClose,
        icon = { Icon(Icons.Filled.Keyboard, null) },
        title = { Text("キーボードショートカット") },
        text = {
            Column(Modifier.widthIn(max = 520.dp).verticalScroll(rememberScrollState())) {
                rows.forEach { (k, v) ->
                    Row(Modifier.fillMaxWidth().padding(vertical = 4.dp), verticalAlignment = Alignment.CenterVertically) {
                        Surface(shape = RoundedCornerShape(8.dp), color = MaterialTheme.colorScheme.secondaryContainer) {
                            Text(k, Modifier.padding(horizontal = 8.dp, vertical = 2.dp), style = MaterialTheme.typography.labelLarge)
                        }
                        Spacer(Modifier.width(12.dp))
                        Text(v, style = MaterialTheme.typography.bodyMedium)
                    }
                }
            }
        },
        confirmButton = { TextButton(onClick = onClose) { Text("閉じる") } },
    )
}

// ---------------- crash recovery (home screen) ----------------
@Composable
fun RecoveryDialog(state: AppState, onClose: () -> Unit) {
    AlertDialog(
        onDismissRequest = onClose,
        icon = { Icon(Icons.Filled.Restore, null) },
        title = { Text("保存されていない作業があります") },
        text = {
            Column(Modifier.widthIn(max = 520.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                Text("前回、保存せずに終了したプロジェクトの自動保存が見つかりました。", color = MaterialTheme.colorScheme.onSurfaceVariant)
                state.autosaves.take(8).forEach { a ->
                    OutlinedCard(shape = RoundedCornerShape(16.dp)) {
                        Row(Modifier.padding(start = 14.dp, end = 4.dp, top = 6.dp, bottom = 6.dp), verticalAlignment = Alignment.CenterVertically) {
                            Column(Modifier.weight(1f)) {
                                Text(a.name.ifBlank { "無題" }, style = MaterialTheme.typography.titleSmall)
                                Text("${formatTime(a.duration)} ・ ${a.lines} セリフ", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                            }
                            TextButton(onClick = { state.discardAutosave(a) }) { Text("破棄") }
                            Button(onClick = { state.restoreAutosave(a); onClose() }) { Text("復元") }
                        }
                    }
                }
            }
        },
        confirmButton = { TextButton(onClick = onClose) { Text("あとで") } },
    )
}

@Composable
private fun LoadingIndicatorCompat() = CircularProgressIndicator(Modifier.padding(16.dp))

@Composable
private fun Modifier.horizontalScrollCompat(): Modifier = this.then(Modifier.horizontalScroll(rememberScrollState()))
