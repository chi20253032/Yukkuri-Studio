package studio.yukkuri.ui

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.OpenInNew
import androidx.compose.material.icons.filled.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import studio.yukkuri.data.ProjectTemplate
import studio.yukkuri.data.RecentEntry
import studio.yukkuri.data.formatTime

private fun templateIcon(id: String): ImageVector = when (id) {
    "explainer" -> Icons.Filled.School
    "game" -> Icons.Filled.SportsEsports
    "short" -> Icons.Filled.Smartphone
    "chat" -> Icons.Filled.Forum
    "news" -> Icons.Filled.Newspaper
    "ranking" -> Icons.Filled.EmojiEvents
    "story" -> Icons.Filled.AutoStories
    else -> Icons.Filled.DashboardCustomize
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class, ExperimentalMaterial3Api::class)
@Composable
fun HomeScreen(state: AppState, onSettings: () -> Unit) {
    LaunchedEffect(Unit) { runCatching { state.refreshRecent() } }
    UpdateFailedDialog(state)
    val cs = MaterialTheme.colorScheme
    var recoveryClosed by remember { mutableStateOf(false) }
    if (state.autosaves.isNotEmpty() && !recoveryClosed) RecoveryDialog(state) { recoveryClosed = true }
    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text("Yukkuri Studio", style = MaterialTheme.typography.titleLargeEmphasized) },
                actions = {
                    if (state.autosaves.isNotEmpty()) IconButton(onClick = { recoveryClosed = false }) { Icon(Icons.Filled.Restore, "自動保存から復元") }
                    TextButton(onClick = { state.launch { state.checkUpdate(silent = false) } }) { Text("v" + state.appVersion()) }
                    StatusChips(state)
                    IconButton(onClick = onSettings) { Icon(Icons.Filled.Settings, "設定") }
                },
            )
        },
    ) { pad ->
        LazyVerticalGrid(
            columns = GridCells.Adaptive(260.dp),
            modifier = Modifier.fillMaxSize().padding(pad),
            contentPadding = PaddingValues(if (isCompact()) 12.dp else 24.dp),
            horizontalArrangement = Arrangement.spacedBy(16.dp),
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            item(span = { GridItemSpan(maxLineSpan) }) { Hero(state) }
            if (!state.config.guideDone && state.config.recent.isEmpty()) item(span = { GridItemSpan(maxLineSpan) }) { GuideCard(state) }
            item(span = { GridItemSpan(maxLineSpan) }) {
                Text("テンプレートから作成", style = MaterialTheme.typography.titleMediumEmphasized, modifier = Modifier.padding(top = 8.dp))
            }
            items(state.projectTemplates, key = { "t:" + it.id }) { t -> TemplateCard(state, t) { state.newProject(t.id) } }
            item(span = { GridItemSpan(maxLineSpan) }) {
                Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.padding(top = 16.dp)) {
                    Text("最近のプロジェクト", style = MaterialTheme.typography.titleMediumEmphasized, modifier = Modifier.weight(1f))
                    OutlinedButton(onClick = {
                        state.launch { state.platform.pickOpen("プロジェクトを開く", listOf("ykproj", "ykscript", "ykpack"))?.let { state.openProject(it) } }
                    }) {
                        Icon(Icons.Filled.FolderOpen, null)
                        Spacer(Modifier.width(8.dp))
                        Text("ファイルを開く")
                    }
                }
            }
            if (state.config.recent.isEmpty()) {
                item(span = { GridItemSpan(maxLineSpan) }) {
                    Surface(shape = MaterialTheme.shapes.extraLarge, color = cs.surfaceContainerLow) {
                        Text(
                            "まだプロジェクトがありません。テンプレートか「AIと作る」から始めましょう。",
                            modifier = Modifier.fillMaxWidth().padding(32.dp),
                            color = cs.onSurfaceVariant,
                        )
                    }
                }
            }
            items(state.config.recent, key = { it.path }) { r -> RecentCard(state, r) }
        }
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class, ExperimentalLayoutApi::class)
@Composable
private fun Hero(state: AppState) {
    val cs = MaterialTheme.colorScheme
    var spin by remember { mutableStateOf(false) }
    val angle by animateFloatAsState(if (spin) 360f else 0f, MaterialTheme.motionScheme.slowSpatialSpec())
    LaunchedEffect(Unit) { spin = true }
    Surface(
        shape = RoundedCornerShape(40.dp),
        color = cs.primaryContainer,
        modifier = Modifier.fillMaxWidth(),
    ) {
        Box(Modifier.background(Brush.linearGradient(listOf(cs.primaryContainer, cs.tertiaryContainer)))) {
            Row(Modifier.padding(if (isCompact()) 20.dp else 36.dp), verticalAlignment = Alignment.CenterVertically) {
                Column(Modifier.weight(1f)) {
                    Text("ゆっくりしていってね！", style = if (isCompact()) MaterialTheme.typography.headlineMediumEmphasized else MaterialTheme.typography.displayMediumEmphasized, color = cs.onPrimaryContainer, fontWeight = FontWeight.Black)
                    Spacer(Modifier.height(8.dp))
                    Text(
                        "本物のゆっくりボイス・音素口パク・" + (state.gpu?.takeIf { it.hardware && it.enabled }?.let { "GPU（${it.name}）による高速書き出し" } ?: "高品質レンダリング") + "。AI と一緒に台本から動画まで。",
                        style = MaterialTheme.typography.bodyLarge,
                        color = cs.onPrimaryContainer,
                    )
                    Spacer(Modifier.height(24.dp))
                    FlowRow(horizontalArrangement = Arrangement.spacedBy(12.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                        Button(
                            onClick = { state.newProject("explainer") },
                            contentPadding = PaddingValues(horizontal = 28.dp, vertical = 18.dp),
                            shapes = ButtonDefaults.shapes(),
                        ) {
                            Icon(Icons.Filled.Add, null)
                            Spacer(Modifier.width(8.dp))
                            Text("新規プロジェクト", style = MaterialTheme.typography.titleMedium)
                        }
                        FilledTonalButton(
                            onClick = {
                                state.newProject("explainer")
                                state.aiOpen = true
                            },
                            contentPadding = PaddingValues(horizontal = 28.dp, vertical = 18.dp),
                            shapes = ButtonDefaults.shapes(),
                        ) {
                            Icon(Icons.Filled.AutoAwesome, null)
                            Spacer(Modifier.width(8.dp))
                            Text("AIと作る", style = MaterialTheme.typography.titleMedium)
                        }
                    }
                }
                if (!isCompact()) Box(
                    Modifier.size(150.dp).rotate(angle).clip(MaterialShapes.Cookie9Sided.toShape()).background(cs.primary),
                    contentAlignment = Alignment.Center,
                ) {
                    Icon(Icons.Filled.Movie, null, tint = cs.onPrimary, modifier = Modifier.size(64.dp).rotate(-angle))
                }
            }
        }
    }
}

@Composable
private fun GuideCard(state: AppState) {
    Surface(shape = MaterialTheme.shapes.extraLarge, color = MaterialTheme.colorScheme.tertiaryContainer) {
        Row(Modifier.fillMaxWidth().padding(20.dp), verticalAlignment = Alignment.CenterVertically) {
            Icon(Icons.Filled.TipsAndUpdates, null, Modifier.size(32.dp))
            Column(Modifier.weight(1f).padding(horizontal = 16.dp)) {
                Text("はじめての方へ", style = MaterialTheme.typography.titleMedium)
                Text("4つの手順で、最初の動画を一緒に作ります（約3分）。", style = MaterialTheme.typography.bodyMedium)
            }
            TextButton(onClick = { state.finishGuide() }) { Text("いらない") }
            Button(onClick = { state.guideStep = 1; state.newProject("explainer") }) { Text("ガイドを始める") }
        }
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun TemplateCard(state: AppState, t: ProjectTemplate, onClick: () -> Unit) {
    val shapes = listOf(MaterialShapes.Clover4Leaf, MaterialShapes.Sunny, MaterialShapes.Pill, MaterialShapes.Flower)
    val shape = shapes[state.projectTemplates.indexOf(t).coerceAtLeast(0) % shapes.size]
    var confirm by remember { mutableStateOf(false) }
    ElevatedCard(onClick = onClick, shape = MaterialTheme.shapes.extraLarge) {
        Row(Modifier.padding(20.dp), verticalAlignment = Alignment.CenterVertically) {
            Box(
                Modifier.size(56.dp).clip(shape.toShape()).background(MaterialTheme.colorScheme.secondaryContainer),
                contentAlignment = Alignment.Center,
            ) { Icon(templateIcon(t.id), null, tint = MaterialTheme.colorScheme.onSecondaryContainer) }
            Spacer(Modifier.width(16.dp))
            Column(Modifier.weight(1f)) {
                Text(t.name, style = MaterialTheme.typography.titleMedium)
                Text(t.about, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            if (t.user) IconButton(onClick = { confirm = true }) { Icon(Icons.Filled.Delete, "テンプレートを削除", Modifier.size(20.dp)) }
        }
    }
    if (confirm) AlertDialog(
        onDismissRequest = { confirm = false },
        title = { Text("「${t.name}」を削除しますか？") },
        text = { Text("このテンプレートから作った動画はそのまま残ります。") },
        confirmButton = { Button(onClick = { confirm = false; state.deleteProjectTemplate(t.id) }) { Text("削除") } },
        dismissButton = { TextButton(onClick = { confirm = false }) { Text("キャンセル") } },
    )
}

@Composable
private fun RecentCard(state: AppState, r: RecentEntry) {
    val thumb = remember(r.thumbnail, r.modified) { r.thumbnail?.let { state.platform.loadImage(it) } }
    var menu by remember { mutableStateOf(false) }
    Card(onClick = { state.openProject(r.path) }, shape = MaterialTheme.shapes.large) {
        Column {
            Box(Modifier.fillMaxWidth().aspectRatio(16f / 9f).background(MaterialTheme.colorScheme.surfaceContainerHighest)) {
                if (thumb != null) {
                    Image(thumb, null, contentScale = ContentScale.Crop, modifier = Modifier.fillMaxSize())
                } else {
                    Icon(Icons.Filled.Movie, null, Modifier.align(Alignment.Center).size(48.dp))
                }
                Surface(
                    color = MaterialTheme.colorScheme.inverseSurface.copy(alpha = 0.8f),
                    shape = RoundedCornerShape(8.dp),
                    modifier = Modifier.align(Alignment.BottomEnd).padding(8.dp),
                ) { Text(formatTime(r.duration), Modifier.padding(horizontal = 6.dp, vertical = 2.dp), style = MaterialTheme.typography.labelSmall) }
            }
            Row(Modifier.padding(start = 16.dp, end = 4.dp, top = 8.dp, bottom = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                Column(Modifier.weight(1f)) {
                    Text(r.name, style = MaterialTheme.typography.titleSmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    Text(r.path, style = MaterialTheme.typography.bodySmall, maxLines = 1, overflow = TextOverflow.Ellipsis, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
                Box {
                    IconButton(onClick = { menu = true }) { Icon(Icons.Filled.MoreVert, "メニュー") }
                    DropdownMenu(menu, onDismissRequest = { menu = false }) {
                        DropdownMenuItem(text = { Text("フォルダを開く") }, leadingIcon = { Icon(Icons.AutoMirrored.Filled.OpenInNew, null) }, onClick = {
                            menu = false
                            state.platform.reveal(r.path)
                        })
                        DropdownMenuItem(text = { Text("一覧から削除") }, leadingIcon = { Icon(Icons.Filled.Delete, null) }, onClick = {
                            menu = false
                            state.launch {
                                state.core.call("remove_recent", mapOf("path" to studio.yukkuri.data.str(r.path)))
                                state.refreshRecent()
                            }
                        })
                    }
                }
            }
        }
    }
}

@Composable
fun StatusChips(state: AppState) {
    val voiceOk = state.bouyomiConnected == true
    if (isCompact()) {
        IconButton(onClick = { state.launch { state.checkBouyomi() } }) {
            Icon(if (voiceOk) Icons.Filled.RecordVoiceOver else Icons.Filled.VoiceOverOff, if (voiceOk) "ゆっくりボイス: 接続中" else "ゆっくりボイス: 未接続")
        }
        return
    }
    AssistChip(
        onClick = { state.launch { state.checkBouyomi() } },
        label = { Text(if (voiceOk) "ゆっくりボイス: 接続中" else "ゆっくりボイス: 未接続") },
        leadingIcon = { Icon(if (voiceOk) Icons.Filled.RecordVoiceOver else Icons.Filled.VoiceOverOff, null) },
        modifier = Modifier.padding(end = 8.dp),
    )
}
