package studio.yukkuri.ui

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.expandHorizontally
import androidx.compose.animation.shrinkHorizontally
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.automirrored.filled.Redo
import androidx.compose.material.icons.automirrored.filled.Undo
import androidx.compose.material.icons.automirrored.filled.ViewList
import androidx.compose.material.icons.filled.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.key.*
import androidx.compose.foundation.focusable
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.isAltPressed
import androidx.compose.ui.input.pointer.isCtrlPressed
import androidx.compose.ui.input.pointer.isMetaPressed
import androidx.compose.ui.input.pointer.isShiftPressed
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch
import studio.yukkuri.data.*

@OptIn(ExperimentalMaterial3Api::class, ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun EditorScreen(state: AppState, onSettings: () -> Unit) {
    val p = state.project ?: return
    var editCharacter by remember { mutableStateOf<Character?>(null) }

    val rootFocus = remember { androidx.compose.ui.focus.FocusRequester() }
    // single-key shortcuts only while the editor itself (not a text field / IME) has focus
    var rootFocused by remember { mutableStateOf(false) }
    LaunchedEffect(Unit) {
        runCatching { rootFocus.requestFocus() }
        // clicks on the timeline / preview hand keyboard shortcuts back to the editor
        state.focusEditor = { runCatching { rootFocus.requestFocus() } }
    }
    Scaffold(
        modifier = Modifier
            .focusRequester(rootFocus)
            .onFocusChanged { rootFocused = it.isFocused }
            .focusable()
            // any click on the editor (outside text fields) gives keyboard shortcuts back
            .pointerInput(Unit) {
                awaitPointerEventScope {
                    while (true) {
                        val ev = awaitPointerEvent(androidx.compose.ui.input.pointer.PointerEventPass.Initial)
                        state.altHeld = ev.keyboardModifiers.isAltPressed
                        state.ctrlHeld = ev.keyboardModifiers.isCtrlPressed || ev.keyboardModifiers.isMetaPressed
                        state.shiftHeld = ev.keyboardModifiers.isShiftPressed
                    }
                }
            }
            .onKeyEvent { e -> rootFocused && state.handleShortcut(e, typing = false) }
            .onPreviewKeyEvent { e ->
            state.altHeld = e.isAltPressed
            state.ctrlHeld = e.isCtrlPressed || e.isMetaPressed
            state.shiftHeld = e.isShiftPressed
            state.handleShortcut(e, typing = true)
        },
        topBar = {
            TopAppBar(
                navigationIcon = { IconButton(onClick = { state.goHome() }) { Icon(Icons.AutoMirrored.Filled.ArrowBack, "ホーム") } },
                title = {
                    Column {
                        Text(p.name + if (state.dirty) " •" else "", style = MaterialTheme.typography.titleMediumEmphasized, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        if (!isCompact()) Text(
                            "${p.settings.width}×${p.settings.height} ${p.settings.fps}fps ・ ${formatTime(p.duration)} ・ ${p.lines.size} セリフ",
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                },
                actions = {
                    state.busy?.let {
                        LoadingIndicator(Modifier.size(32.dp))
                        Text(it, style = MaterialTheme.typography.labelMedium, modifier = Modifier.padding(horizontal = 8.dp))
                    }
                    val compact = isCompact()
                    IconButton(onClick = { state.undo() }, enabled = state.canUndo) { Icon(Icons.AutoMirrored.Filled.Undo, "元に戻す" + (state.undoLabel?.let { ": $it" } ?: "")) }
                    if (!compact) {
                        IconButton(onClick = { state.redo() }, enabled = state.canRedo) { Icon(Icons.AutoMirrored.Filled.Redo, "やり直す" + (state.redoLabel?.let { ": $it" } ?: "")) }
                        IconButton(onClick = { state.showPalette = true }) { Icon(Icons.Filled.Search, "コマンドを探す (Ctrl+K)") }
                        IconButton(onClick = { state.showScriptView = true }) { Icon(Icons.AutoMirrored.Filled.ViewList, "台本ビュー") }
                        IconButton(onClick = { state.showScript = true }) { Icon(Icons.Filled.Code, "YKScript") }
                        IconButton(onClick = { state.showProjectSettings = true }) { Icon(Icons.Filled.Tune, "動画設定") }
                        ToolsMenu(state)
                        IconButton(onClick = onSettings) { Icon(Icons.Filled.Settings, "設定") }
                        IconButton(onClick = { state.save() }) { Icon(Icons.Filled.Save, "保存") }
                    }
                    FilledTonalIconToggleButton(checked = state.aiOpen, onCheckedChange = { state.aiOpen = it }) {
                        Icon(Icons.Filled.AutoAwesome, "AIと作る")
                    }
                    if (compact) {
                        FilledIconButton(onClick = { state.showExport = true }) { Icon(Icons.Filled.Movie, "書き出し") }
                        var more by remember { mutableStateOf(false) }
                        Box {
                            IconButton(onClick = { more = true }) { Icon(Icons.Filled.MoreVert, "その他") }
                            DropdownMenu(more, onDismissRequest = { more = false }) {
                                listOf<Triple<String, androidx.compose.ui.graphics.vector.ImageVector, () -> Unit>>(
                                    Triple("コマンドを探す", Icons.Filled.Search) { state.showPalette = true },
                                    Triple("台本ビュー", Icons.AutoMirrored.Filled.ViewList) { state.showScriptView = true },
                                    Triple("やり直す", Icons.AutoMirrored.Filled.Redo) { state.redo() },
                                    Triple("保存", Icons.Filled.Save) { state.save() },
                                    Triple("一括置換", Icons.Filled.FindReplace) { state.showReplace = true },
                                    Triple("YKScript", Icons.Filled.Code) { state.showScript = true },
                                    Triple("動画設定", Icons.Filled.Tune) { state.showProjectSettings = true },
                                    Triple("設定", Icons.Filled.Settings, onSettings),
                                    Triple("素材ライブラリ", Icons.Filled.PhotoLibrary) { state.showLibrary = true },
                                    Triple("AIで動画を生成", Icons.Filled.AutoAwesome) { state.showAiGenerate = true },
                                    Triple("選択範囲をAIで書き換え", Icons.Filled.EditNote) { state.showAiRewrite = true },
                                    Triple("サムネイル", Icons.Filled.Photo) { state.showThumbnail = true },
                                    Triple("YouTube 投稿素材", Icons.Filled.Description) { state.showYoutube = true },
                                    Triple("書き出しキュー", Icons.Filled.Queue) { state.showQueue = true },
                                ).forEach { (label, icon, action) ->
                                    DropdownMenuItem(text = { Text(label) }, leadingIcon = { Icon(icon, null) }, onClick = { more = false; action() })
                                }
                            }
                        }
                    } else {
                        Spacer(Modifier.width(8.dp))
                        Button(onClick = { state.showExport = true }, shapes = ButtonDefaults.shapes()) {
                            Icon(Icons.Filled.Movie, null)
                            Spacer(Modifier.width(6.dp))
                            Text("書き出し")
                        }
                    }
                    Spacer(Modifier.width(12.dp))
                },
            )
        },
        bottomBar = { InputBar(state) },
    ) { pad ->
        BoxWithConstraints(Modifier.fillMaxSize().padding(pad)) {
        if (maxWidth < 600.dp) {
            CompactEditor(state, onEditCharacter = { editCharacter = it })
            return@BoxWithConstraints
        }
        if (maxWidth < 1000.dp) {
            MediumEditor(state, onEditCharacter = { editCharacter = it })
            return@BoxWithConstraints
        }
        Column(Modifier.fillMaxSize()) {
            UpdateBanner(state)
            GuideBanner(state)
            Row(Modifier.weight(1f).fillMaxWidth()) {
                AssetPanel(state, onEditCharacter = { editCharacter = it }, modifier = Modifier.width(270.dp).fillMaxHeight())
                PreviewPane(state, Modifier.weight(1f).fillMaxHeight())
                AnimatedVisibility(state.aiOpen, enter = expandHorizontally(), exit = shrinkHorizontally()) {
                    AiPanel(state, Modifier.width(400.dp).fillMaxHeight())
                }
                AnimatedVisibility(!state.aiOpen) {
                    Inspector(state, Modifier.width(320.dp).fillMaxHeight())
                }
            }
            Timeline(state, Modifier.fillMaxWidth().height(minOf(timelineHeight, this@BoxWithConstraints.maxHeight * 0.5f)))
        }
        }
    }
    if (state.showExport) ExportDialog(state) { state.showExport = false }
    if (state.showScript) ScriptDialog(state) { state.showScript = false }
    if (state.showProjectSettings) ProjectSettingsDialog(state) { state.showProjectSettings = false }
    if (state.showReplace) ReplaceDialog(state) { state.showReplace = false }
    editCharacter?.let { c -> CharacterDialog(state, c) { editCharacter = null } }
    if (state.showRecorder) RecorderDialog(state) { state.showRecorder = false }
    if (state.missingFiles.isNotEmpty()) RelinkDialog(state)
    V2Dialogs(state)
    V3Dialogs(state)
}

val timelineHeight = 40.dp + 22.dp + 28.dp * Layers.names.size + 14.dp + 8.dp

@Composable
private fun ToolsMenu(state: AppState) {
    var open by remember { mutableStateOf(false) }
    Box {
        IconButton(onClick = { open = true }) { Icon(Icons.Filled.Apps, "ツール") }
        DropdownMenu(open, onDismissRequest = { open = false }) {
            toolGroups.forEachIndexed { i, ids ->
                if (i > 0) HorizontalDivider()
                ids.mapNotNull { id -> editorCommands.firstOrNull { it.id == id } }.filter { !it.desktopOnly || state.platform.isDesktop }.forEach { c ->
                    val keys = prettyShortcut(state.keysOf(c))
                    DropdownMenuItem(
                        text = { Text(c.label) }, leadingIcon = { Icon(c.icon, null) },
                        trailingIcon = { if (keys.isNotEmpty()) Text(keys, style = MaterialTheme.typography.labelSmall) },
                        onClick = { open = false; c.action(state) },
                    )
                }
            }
        }
    }
}

private val toolGroups = listOf(
    listOf("ai_generate", "ai_direct", "ai_opening", "ai_ending", "ai_review", "ai_rewrite", "youtube"),
    listOf("lint", "import", "replace", "expressions", "subtitle_templates"),
    listOf("library", "sounds", "mic", "thumbnail"),
    listOf("bundle", "queue", "package", "save_template"),
    listOf("history", "shortcuts", "guide"),
)

/** Tablets / narrow windows: preview + side panel, timeline below. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun MediumEditor(state: AppState, onEditCharacter: (Character) -> Unit) {
    var side by remember { mutableStateOf(0) }
    LaunchedEffect(state.aiOpen) { if (state.aiOpen) side = 2 }
    Column(Modifier.fillMaxSize()) {
        UpdateBanner(state)
        GuideBanner(state)
        Row(Modifier.weight(1f).fillMaxWidth()) {
            PreviewPane(state, Modifier.weight(1f).fillMaxHeight())
            Column(Modifier.width(320.dp).fillMaxHeight()) {
                PrimaryTabRow(selectedTabIndex = side) {
                    listOf("詳細", "素材", "AI").forEachIndexed { i, t -> Tab(selected = side == i, onClick = { side = i }, text = { Text(t) }) }
                }
                Box(Modifier.weight(1f)) {
                    when (side) {
                        0 -> Inspector(state, Modifier.fillMaxSize())
                        1 -> AssetPanel(state, onEditCharacter, Modifier.fillMaxSize())
                        else -> AiPanel(state, Modifier.fillMaxSize())
                    }
                }
            }
        }
        Timeline(state, Modifier.fillMaxWidth().height(timelineHeight.coerceAtMost(260.dp)))
    }
}

@Composable
fun UpdateBanner(state: AppState) {
    val u = state.update ?: return
    var hidden by remember { mutableStateOf(false) }
    if (!u.available || hidden) return
    Surface(color = MaterialTheme.colorScheme.primaryContainer, modifier = Modifier.fillMaxWidth()) {
        Row(Modifier.padding(horizontal = 16.dp, vertical = 6.dp), verticalAlignment = Alignment.CenterVertically) {
            Icon(Icons.Filled.NewReleases, null)
            Spacer(Modifier.width(10.dp))
            Text("新しいバージョン v${u.latest} が出ています（現在 v${u.current}）", Modifier.weight(1f), style = MaterialTheme.typography.bodyMedium)
            val prog = state.updateProgress
            if (prog != null) {
                LinearProgressIndicator(progress = { prog }, modifier = Modifier.width(160.dp))
            } else {
                TextButton(onClick = { state.platform.openUrl(u.url) }) { Text("変更点") }
                Button(onClick = { state.installUpdate() }) { Text(if (state.platform.isDesktop && u.asset != null) "今すぐ更新" else "ダウンロード") }
                IconButton(onClick = { hidden = true }) { Icon(Icons.Filled.Close, "閉じる") }
            }
        }
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun PreviewPane(state: AppState, modifier: Modifier, compact: Boolean = false) {
    val p = state.project ?: return
    LaunchedEffect(p) { state.requestFrame() }
    Column(modifier.padding(if (compact) 8.dp else 12.dp), horizontalAlignment = Alignment.CenterHorizontally) {
        Box(
            (if (compact) Modifier.fillMaxWidth().aspectRatio(p.settings.width.toFloat() / p.settings.height.coerceAtLeast(1)) else Modifier.weight(1f).fillMaxWidth())
                .clip(RoundedCornerShape(if (compact) 12.dp else 20.dp)).background(Color.Black),
            contentAlignment = Alignment.Center,
        ) {
            val img = state.preview
            if (img != null) {
                Image(img, "プレビュー", contentScale = ContentScale.Fit, filterQuality = androidx.compose.ui.graphics.FilterQuality.High, modifier = Modifier.fillMaxSize())
                PreviewOverlay(state, Modifier.fillMaxSize())
            } else {
                LoadingIndicator()
            }
        }
        Spacer(Modifier.height(if (compact) 4.dp else 8.dp))
        val toolbar: @Composable () -> Unit = {
            HorizontalFloatingToolbar(expanded = true) {
                IconButton(onClick = { state.seek(0.0) }) { Icon(Icons.Filled.SkipPrevious, "先頭") }
                IconButton(onClick = { state.seek(state.time - 1.0 / p.settings.fps) }) { Icon(Icons.Filled.FastRewind, "前のフレーム") }
                FilledIconButton(onClick = { state.togglePlay() }, shapes = IconButtonDefaults.shapes()) {
                    Icon(if (state.playing) Icons.Filled.Pause else Icons.Filled.PlayArrow, "再生/停止")
                }
                IconButton(onClick = { state.seek(state.time + 1.0 / p.settings.fps) }) { Icon(Icons.Filled.FastForward, "次のフレーム") }
                IconButton(onClick = { state.seek(p.duration) }) { Icon(Icons.Filled.SkipNext, "末尾") }
            }
        }
        val seekBar: @Composable RowScope.() -> Unit = {
            Text(formatTime(state.time), style = if (compact) MaterialTheme.typography.labelMedium else MaterialTheme.typography.titleMedium, maxLines = 1)
            Slider(
                value = state.time.toFloat(),
                onValueChange = { state.seek(it.toDouble()) },
                valueRange = 0f..(p.duration.toFloat().coerceAtLeast(0.1f)),
                modifier = Modifier.weight(1f).padding(horizontal = if (compact) 8.dp else 12.dp),
            )
            if (state.playing && state.playScale < 0.99f && state.config.autoQuality) Text("軽量表示 ${(state.playScale * 100).toInt()}%  ", style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.tertiary, maxLines = 1)
            Text(formatTime(p.duration), style = if (compact) MaterialTheme.typography.labelMedium else MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1)
        }
        if (compact) {
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically, content = seekBar)
            toolbar()
        } else {
            Row(verticalAlignment = Alignment.CenterVertically) {
                toolbar()
                Spacer(Modifier.width(12.dp))
                seekBar()
            }
        }
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun AssetPanel(state: AppState, onEditCharacter: (Character) -> Unit, modifier: Modifier) {
    val p = state.project ?: return
    Surface(modifier.padding(start = 12.dp, top = 12.dp, bottom = 12.dp), shape = RoundedCornerShape(24.dp), color = MaterialTheme.colorScheme.surfaceContainerLow) {
        Column(Modifier.padding(12.dp).fillMaxSize().verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Text("キャラクター", style = MaterialTheme.typography.titleSmall)
            p.characters.forEach { c ->
                ListItem(
                    headlineContent = { Text(c.name, maxLines = 1, softWrap = false, overflow = TextOverflow.Ellipsis) },
                    supportingContent = { Text("${c.voice.engine.label} / ${c.voice.voice}", maxLines = 1, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.bodySmall) },
                    leadingContent = {
                        Box(Modifier.size(36.dp).clip(MaterialShapes.Circle.toShape()).background(Color(c.outline.r, c.outline.g, c.outline.b)), contentAlignment = Alignment.Center) {
                            Text(c.name.take(1), color = Color.White)
                        }
                    },
                    trailingContent = {
                        Row(horizontalArrangement = Arrangement.spacedBy((-8).dp)) {
                            val visible = p.characterVisible(c.id, state.time)
                            IconButton(modifier = Modifier.size(36.dp), onClick = {
                                // show/hide the portrait from the playhead on (voice & subtitles continue)
                                state.addItem(Item(id = "", layer = Layers.SCENE, start = state.time, duration = 0.1, kind = ItemKind.Visibility(c.id, !visible)))
                            }) { Icon(if (visible) Icons.Filled.Visibility else Icons.Filled.VisibilityOff, if (visible) "立ち絵を隠す" else "立ち絵を表示", Modifier.size(20.dp)) }
                            IconButton(modifier = Modifier.size(36.dp), onClick = { onEditCharacter(c) }) { Icon(Icons.Filled.Edit, "編集", Modifier.size(20.dp)) }
                        }
                    },
                    colors = ListItemDefaults.colors(containerColor = Color.Transparent),
                    modifier = Modifier.clip(RoundedCornerShape(16.dp)),
                )
            }
            TextButton(onClick = {
                val n = p.characters.size + 1
                onEditCharacter(Character(id = "chara$n", name = "キャラ$n", side = Side.Center))
            }) {
                Icon(Icons.Filled.PersonAdd, null)
                Spacer(Modifier.width(8.dp))
                Text("キャラクターを追加")
            }
            HorizontalDivider()
            Text("素材を追加（再生位置に配置）", style = MaterialTheme.typography.titleSmall)
            AddButton(Icons.Filled.PhotoLibrary, "素材ライブラリから") { state.showLibrary = true }
            var fxMenu by remember { mutableStateOf(false) }
            Box {
                AddButton(Icons.Filled.AutoFixHigh, "エフェクト") { fxMenu = true }
                DropdownMenu(fxMenu, onDismissRequest = { fxMenu = false }) {
                    EffectKind.entries.forEach { fx ->
                        DropdownMenuItem(text = { Text(fx.label) }, onClick = { fxMenu = false; state.addEffect(fx) })
                    }
                }
            }
            var shapeMenu by remember { mutableStateOf(false) }
            Box {
                AddButton(Icons.Filled.Category, "図形・表・グラフ") { shapeMenu = true }
                DropdownMenu(shapeMenu, onDismissRequest = { shapeMenu = false }) {
                    ShapeKind.entries.forEach { k -> DropdownMenuItem(text = { Text(k.label) }, onClick = { shapeMenu = false; state.addShape(k) }) }
                }
            }
            AddButton(Icons.Filled.LibraryMusic, "内蔵の効果音・BGM") { state.showSounds = true }
            AddButton(Icons.Filled.Title, "テロップ") {
                state.addItem(state.newItemAt(ItemKind.Telop("テロップ"), Layers.TELOP).copy(animIn = Anim.Pop))
            }
            AddButton(Icons.Filled.Image, "画像") {
                state.platform.pickOpen("画像を選択", listOf("png", "jpg", "jpeg", "webp", "gif"))?.let {
                    state.addItem(state.newItemAt(ItemKind.Image(it), Layers.IMAGE, 5.0))
                }
            }
            AddButton(Icons.Filled.Wallpaper, "背景画像") {
                state.platform.pickOpen("背景画像を選択", listOf("png", "jpg", "jpeg", "webp"))?.let {
                    state.addItem(state.newItemAt(ItemKind.Bg(Background.Image(it)), Layers.BACKGROUND, 1.0).copy(animIn = Anim.None, animOut = Anim.None))
                }
            }
            AddButton(Icons.Filled.VideoFile, "動画") {
                state.platform.pickOpen("動画を選択", listOf("mp4", "mov", "mkv", "webm", "avi", "m4v"))?.let { state.addVideoToTimeline(it) }
            }
            if (state.platform.isDesktop) {
                AddButton(Icons.Filled.FiberManualRecord, if (state.recordStatus.recording) "録画中…" else "画面を録画") { state.showRecorder = true }
                AddButton(Icons.Filled.Mic, "マイクで録音") { state.showMic = true }
            }
            AddButton(Icons.Filled.MusicNote, "BGM") {
                state.platform.pickOpen("BGM を選択", listOf("mp3", "wav", "ogg", "m4a", "flac"))?.let {
                    state.addItem(state.newItemAt(ItemKind.Bgm(it), Layers.BGM, 1.0))
                }
            }
            AddButton(Icons.Filled.GraphicEq, "効果音") {
                state.platform.pickOpen("効果音を選択", listOf("mp3", "wav", "ogg", "m4a", "flac"))?.let {
                    state.addItem(state.newItemAt(ItemKind.Se(it), Layers.SE, 1.0))
                }
            }
            AddButton(Icons.Filled.ViewCarousel, "シーン（章）") {
                state.addItem(state.newItemAt(ItemKind.Scene("新しいシーン"), Layers.SCENE, 2.2).copy(animIn = Anim.None, animOut = Anim.None))
            }
        }
    }
}

@Composable
private fun AddButton(icon: androidx.compose.ui.graphics.vector.ImageVector, label: String, onClick: suspend () -> Unit) {
    val scope = rememberCoroutineScope()
    FilledTonalButton(onClick = { scope.launch { onClick() } }, modifier = Modifier.fillMaxWidth(), contentPadding = PaddingValues(horizontal = 16.dp, vertical = 8.dp)) {
        Icon(icon, null, Modifier.size(20.dp))
        Spacer(Modifier.width(8.dp))
        Text(label, Modifier.weight(1f))
        Icon(Icons.Filled.Add, null, Modifier.size(18.dp))
    }
}

/** YMM4-style bottom input bar: pick speaker + expression, type, Enter to add. */
@OptIn(ExperimentalMaterial3ExpressiveApi::class, ExperimentalLayoutApi::class)
@Composable
fun InputBar(state: AppState) {
    val p = state.project ?: return
    var text by remember { mutableStateOf("") }
    val compact = isCompact()
    Surface(color = MaterialTheme.colorScheme.surfaceContainer, tonalElevation = 3.dp, modifier = Modifier.imePadding()) {
        FlowRow(
            Modifier.fillMaxWidth().padding(horizontal = if (compact) 8.dp else 16.dp, vertical = if (compact) 6.dp else 10.dp),
            verticalArrangement = Arrangement.spacedBy(6.dp, Alignment.CenterVertically),
            horizontalArrangement = Arrangement.spacedBy(if (compact) 6.dp else 10.dp),
            itemVerticalAlignment = Alignment.CenterVertically,
            maxItemsInEachRow = if (compact) 2 else Int.MAX_VALUE,
        ) {
            Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(ButtonGroupDefaults.ConnectedSpaceBetween)) {
                p.characters.forEachIndexed { i, c ->
                    ToggleButton(
                        checked = state.inputCharacter == c.id,
                        onCheckedChange = { state.inputCharacter = c.id },
                        shapes = when {
                            p.characters.size == 1 -> ButtonGroupDefaults.connectedMiddleButtonShapes()
                            i == 0 -> ButtonGroupDefaults.connectedLeadingButtonShapes()
                            i == p.characters.lastIndex -> ButtonGroupDefaults.connectedTrailingButtonShapes()
                            else -> ButtonGroupDefaults.connectedMiddleButtonShapes()
                        },
                    ) { Text(c.name) }
                }
            }
            var exprMenu by remember { mutableStateOf(false) }
            Box {
                OutlinedButton(onClick = { exprMenu = true }) {
                    Icon(Icons.Filled.EmojiEmotions, null, Modifier.size(18.dp))
                    Spacer(Modifier.width(6.dp))
                    Text(state.inputExpression.label)
                }
                DropdownMenu(exprMenu, onDismissRequest = { exprMenu = false }) {
                    Expression.entries.forEach { e ->
                        DropdownMenuItem(text = { Text(e.label) }, onClick = {
                            state.inputExpression = e
                            exprMenu = false
                        })
                    }
                }
            }
            Row(if (compact) Modifier.fillMaxWidth() else Modifier.weight(1f), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(if (compact) 6.dp else 10.dp)) {
            OutlinedTextField(
                value = text,
                onValueChange = { text = it },
                placeholder = { Text(if (compact) "セリフを入力" else "セリフを入力して Enter（{漢字|よみ} で読み指定、Tab で話者切替）", maxLines = 1) },
                singleLine = true,
                shape = RoundedCornerShape(28.dp),
                modifier = Modifier.weight(1f).onPreviewKeyEvent { e ->
                    if (e.type != KeyEventType.KeyDown) return@onPreviewKeyEvent false
                    when {
                        e.key == Key.Enter || e.key == Key.NumPadEnter -> {
                            if (text.isNotBlank()) {
                                state.addLine(text.trim())
                                text = ""
                            }
                            true
                        }
                        e.key == Key.Tab -> {
                            val idx = p.characters.indexOfFirst { it.id == state.inputCharacter }
                            val n = p.characters.size.coerceAtLeast(1)
                            val next = if (e.isShiftPressed) (idx - 1 + n) % n else (idx + 1) % n
                            p.characters.getOrNull(next)?.let { state.inputCharacter = it.id }
                            true
                        }
                        (e.isCtrlPressed || e.isAltPressed) && e.key in digitKeys -> {
                            p.characters.getOrNull(digitKeys.indexOf(e.key))?.let { state.inputCharacter = it.id }
                            true
                        }
                        else -> false
                    }
                },
            )
            if (!compact) IconButton(onClick = { if (text.isNotBlank()) state.previewVoice(text) }) { Icon(Icons.Filled.Hearing, "試聴") }
            val add = {
                if (text.isNotBlank()) {
                    state.addLine(text.trim())
                    text = ""
                }
            }
            if (compact) {
                FilledIconButton(onClick = add, enabled = text.isNotBlank(), shapes = IconButtonDefaults.shapes()) { Icon(Icons.Filled.Add, "追加") }
            } else {
                Button(onClick = add, shapes = ButtonDefaults.shapes(), enabled = text.isNotBlank()) {
                    Icon(Icons.Filled.Add, null)
                    Spacer(Modifier.width(6.dp))
                    Text("追加")
                }
            }
            }
        }
    }
}

private val digitKeys = listOf(Key.One, Key.Two, Key.Three, Key.Four, Key.Five, Key.Six, Key.Seven, Key.Eight, Key.Nine)


/** Phone layout: preview on top, then a tab switcher for timeline / properties / assets / AI. */
@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun CompactEditor(state: AppState, onEditCharacter: (Character) -> Unit) {
    var tab by remember { mutableStateOf(0) }
    LaunchedEffect(state.aiOpen) { if (state.aiOpen) tab = 3 }
    Column(Modifier.fillMaxSize()) {
        GuideBanner(state)
        PreviewPane(state, Modifier.fillMaxWidth(), compact = true)
        PrimaryTabRowCompat(tab) { tab = it }
        Box(Modifier.weight(1f).fillMaxWidth()) {
            when (tab) {
                0 -> Timeline(state, Modifier.fillMaxSize())
                1 -> Inspector(state, Modifier.fillMaxSize())
                2 -> AssetPanel(state, onEditCharacter, Modifier.fillMaxSize())
                else -> AiPanel(state, Modifier.fillMaxSize())
            }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun PrimaryTabRowCompat(tab: Int, onTab: (Int) -> Unit) {
    PrimaryTabRow(selectedTabIndex = tab) {
        listOf("編集", "詳細", "素材", "AI").forEachIndexed { i, t ->
            Tab(selected = tab == i, onClick = { onTab(i) }, text = { Text(t, maxLines = 1, softWrap = false, style = MaterialTheme.typography.labelMedium) })
        }
    }
}
