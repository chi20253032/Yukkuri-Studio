package studio.yukkuri.ui

import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.ZoomIn
import androidx.compose.material.icons.filled.ZoomOut
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import studio.yukkuri.data.*
import kotlin.math.roundToInt

private val laneHeight = 28.dp

/** `{漢字|よみ}` → `漢字` (same as the subtitle shows). */
fun displayText(s: String): String = Regex("""\{([^|{}]*)\|[^{}]*\}""").replace(s) { it.groupValues[1] }
private val headerWidth = 72.dp

private fun itemLabel(p: Project, it: Item): String = when (val k = it.kind) {
    is ItemKind.Line -> (p.character(k.character)?.name ?: k.character) + ": " + displayText(k.text)
    is ItemKind.Telop -> "T " + k.text
    is ItemKind.Image -> "🖼 " + k.path.substringAfterLast('/').substringAfterLast('\\')
    is ItemKind.Bg -> "背景"
    is ItemKind.Bgm -> "♪ " + k.path.substringAfterLast('/').substringAfterLast('\\')
    is ItemKind.Se -> "SE " + k.path.substringAfterLast('/').substringAfterLast('\\')
    is ItemKind.Scene -> "▶ " + k.title
    is ItemKind.Video -> "🎬 " + k.path.substringAfterLast('/').substringAfterLast('\\')
    is ItemKind.Visibility -> (if (k.visible) "表示: " else "非表示: ") + (p.character(k.character)?.name ?: k.character)
}

@Composable
private fun itemColor(p: Project, it: Item): Color {
    val cs = MaterialTheme.colorScheme
    return when (val k = it.kind) {
        is ItemKind.Line -> p.character(k.character)?.outline?.let { Color(it.r, it.g, it.b) } ?: cs.primary
        is ItemKind.Telop -> cs.tertiary
        is ItemKind.Image, is ItemKind.Bg -> cs.secondary
        is ItemKind.Bgm, is ItemKind.Se -> Color(0xFF2E7D32)
        is ItemKind.Scene -> cs.inversePrimary
        is ItemKind.Video -> Color(0xFF6A1B9A)
        is ItemKind.Visibility -> cs.outline
    }
}

@Composable
fun Timeline(state: AppState, modifier: Modifier) {
    val p = state.project ?: return
    var pxPerSec by remember { mutableStateOf(80f) }
    val scroll = rememberScrollState()
    val density = LocalDensity.current
    val total = (p.duration + 10.0).coerceAtLeast(30.0)
    val widthDp = with(density) { (total * pxPerSec).toFloat().toDp() }

    // keep playhead visible while playing
    LaunchedEffect(state.time, state.playing) {
        if (state.playing) {
            val x = (state.time * pxPerSec).toInt()
            if (x < scroll.value || x > scroll.value + 900) scroll.scrollTo((x - 100).coerceAtLeast(0))
        }
    }

    Surface(modifier, color = MaterialTheme.colorScheme.surfaceContainerLow) {
        Column {
            Row(Modifier.fillMaxWidth().height(36.dp).padding(horizontal = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                Text("タイムライン", style = MaterialTheme.typography.labelLarge, modifier = Modifier.weight(1f).padding(start = 8.dp))
                IconButton(onClick = { pxPerSec = (pxPerSec / 1.4f).coerceAtLeast(8f) }) { Icon(Icons.Filled.ZoomOut, "縮小") }
                IconButton(onClick = { pxPerSec = (pxPerSec * 1.4f).coerceAtMost(800f) }) { Icon(Icons.Filled.ZoomIn, "拡大") }
            }
            Row(Modifier.fillMaxSize()) {
                Column(Modifier.width(headerWidth).padding(top = 18.dp)) {
                    Layers.names.forEach { n ->
                        Box(Modifier.height(laneHeight).fillMaxWidth().padding(start = 12.dp), contentAlignment = Alignment.CenterStart) {
                            Text(n, style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1)
                        }
                    }
                }
                Box(Modifier.weight(1f).fillMaxHeight().horizontalScroll(scroll)) {
                    Box(Modifier.width(widthDp).fillMaxHeight()) {
                        Ruler(state, total, pxPerSec)
                        Column(Modifier.padding(top = 18.dp)) {
                            Layers.names.indices.forEach { layer ->
                                Box(
                                    Modifier.height(laneHeight).fillMaxWidth()
                                        .background(if (layer % 2 == 0) MaterialTheme.colorScheme.surfaceContainer else MaterialTheme.colorScheme.surfaceContainerLow)
                                        .pointerInput(pxPerSec) {
                                            detectTapGestures { o -> state.selected = null; state.seek(o.x / pxPerSec.toDouble()) }
                                        },
                                ) {
                                    p.items.filter { it.layer == layer }.forEach { item -> TimelineItem(state, p, item, pxPerSec) }
                                }
                            }
                        }
                        // playhead
                        val x = with(density) { (state.time * pxPerSec).toFloat().toDp() }
                        Box(Modifier.offset(x = x).width(2.dp).fillMaxHeight().background(MaterialTheme.colorScheme.error))
                    }
                }
            }
        }
    }
}

@Composable
private fun Ruler(state: AppState, total: Double, pxPerSec: Float) {
    val density = LocalDensity.current
    val step = when {
        pxPerSec > 200 -> 0.5
        pxPerSec > 60 -> 1.0
        pxPerSec > 20 -> 5.0
        else -> 10.0
    }
    Box(Modifier.fillMaxWidth().height(18.dp).pointerInput(pxPerSec) {
        detectTapGestures { o -> state.seek(o.x / pxPerSec.toDouble()) }
    }) {
        var t = 0.0
        while (t < total) {
            val x = with(density) { (t * pxPerSec).toFloat().toDp() }
            Text(
                formatTime(t).substringBefore('.'),
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.offset(x = x + 2.dp),
            )
            Box(Modifier.offset(x = x).width(1.dp).height(18.dp).background(MaterialTheme.colorScheme.outlineVariant))
            t += step
        }
    }
}

@Composable
private fun TimelineItem(state: AppState, p: Project, item: Item, pxPerSec: Float) {
    val density = LocalDensity.current
    var drag by remember(item.id, item.start) { mutableStateOf(0f) }
    val x = (item.start * pxPerSec).toFloat() + drag
    val w = with(density) { (item.duration * pxPerSec).toFloat().coerceAtLeast(6f).toDp() }
    val sel = state.selected == item.id
    val color = itemColor(p, item)
    val voiced = item.kind !is ItemKind.Line || true
    Box(
        Modifier
            .offset { IntOffset(x.roundToInt(), 0) }
            .width(w)
            .fillMaxHeight()
            .padding(vertical = 2.dp)
            .clip(RoundedCornerShape(8.dp))
            .background(color.copy(alpha = if (sel) 0.95f else 0.7f))
            .then(if (sel) Modifier.border(2.dp, MaterialTheme.colorScheme.onSurface, RoundedCornerShape(8.dp)) else Modifier)
            .pointerInput(item.id, item.start, pxPerSec) {
                detectTapGestures(onTap = {
                    state.selected = item.id
                    state.seek(item.start + 0.01)
                })
            }
            .pointerInput(item.id, item.start, pxPerSec) {
                detectDragGestures(
                    onDragStart = { state.selected = item.id },
                    onDragEnd = {
                        val ns = (item.start + drag / pxPerSec).coerceAtLeast(0.0)
                        drag = 0f
                        state.moveItem(item.id, ns)
                    },
                    onDragCancel = { drag = 0f },
                ) { change, d ->
                    change.consume()
                    drag += d.x
                }
            },
        contentAlignment = Alignment.CenterStart,
    ) {
        if (voiced) {
            Text(
                itemLabel(p, item),
                color = Color.White,
                style = MaterialTheme.typography.labelSmall,
                maxLines = 1,
                overflow = TextOverflow.Clip,
                modifier = Modifier.padding(horizontal = 6.dp),
            )
        }
    }
}

@Suppress("unused")
private fun ScrollState.visible(): IntRange = value..(value + viewportSize)
