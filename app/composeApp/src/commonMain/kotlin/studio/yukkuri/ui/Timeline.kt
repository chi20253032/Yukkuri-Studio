package studio.yukkuri.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.VolumeOff
import androidx.compose.material.icons.automirrored.filled.VolumeUp
import androidx.compose.material.icons.filled.*
import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.clickable
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.PointerIcon
import androidx.compose.ui.input.pointer.pointerHoverIcon
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import studio.yukkuri.data.*
import kotlin.math.roundToInt

private val laneHeight = 28.dp
private val rulerHeight = 22.dp

/** `{漢字|よみ}` → `漢字` (same as the subtitle shows). */
fun displayText(s: String): String = Regex("""\{([^|{}]*)\|[^{}]*\}""").replace(s) { it.groupValues[1] }
private val minimapHeight = 14.dp

private fun fileName(p: String) = p.substringAfterLast('/').substringAfterLast('\\')

fun itemLabel(p: Project, it: Item): String = when (val k = it.kind) {
    is ItemKind.Line -> (p.character(k.character)?.name ?: k.character) + ": " + displayText(k.text)
    is ItemKind.Telop -> "T " + k.text
    is ItemKind.Image -> "🖼 " + fileName(k.path)
    is ItemKind.Bg -> "背景"
    is ItemKind.Bgm -> "♪ " + fileName(k.path)
    is ItemKind.Se -> "SE " + fileName(k.path)
    is ItemKind.Scene -> "▶ " + k.title
    is ItemKind.Video -> "🎬 " + fileName(k.path)
    is ItemKind.Visibility -> (if (k.visible) "表示: " else "非表示: ") + (p.character(k.character)?.name ?: k.character)
    is ItemKind.Effect -> "✦ " + k.effect.label
    is ItemKind.Shape -> "◆ " + k.shape.label + if (k.text.isBlank()) "" else ": " + k.text.lineSequence().first()
}

@Composable
private fun itemColor(p: Project, it: Item): Color {
    val cs = MaterialTheme.colorScheme
    it.extra.color?.let { c -> return Color(c.r, c.g, c.b) }
    return when (val k = it.kind) {
        is ItemKind.Line -> p.character(k.character)?.outline?.let { Color(it.r, it.g, it.b) } ?: cs.primary
        is ItemKind.Telop -> cs.tertiary
        is ItemKind.Image, is ItemKind.Bg -> cs.secondary
        is ItemKind.Bgm, is ItemKind.Se -> Color(0xFF2E7D32)
        is ItemKind.Scene -> cs.inversePrimary
        is ItemKind.Video -> Color(0xFF6A1B9A)
        is ItemKind.Visibility -> cs.outline
        is ItemKind.Effect -> Color(0xFFE65100)
        is ItemKind.Shape -> Color(0xFF00796B)
    }
}

/** Line durations come from the synthesized voice, so they can't be stretched. */
private fun resizable(it: Item) = it.kind !is ItemKind.Line && it.kind !is ItemKind.Visibility

/** Live drag state shared by all items so a multi-selection moves together. */
private class DragState {
    var ids by mutableStateOf<Set<String>>(emptySet())
    var dx by mutableStateOf(0.0)      // seconds (already snapped)
    var dLayer by mutableStateOf(0)
    var resizeId by mutableStateOf<String?>(null)
    var resizeStart by mutableStateOf(0.0)
    var resizeEnd by mutableStateOf(0.0)
    var guide by mutableStateOf<Double?>(null)
}

@Composable
fun Timeline(state: AppState, modifier: Modifier) {
    val p = state.project ?: return
    val pxPerSec = state.tlZoom
    val scroll = rememberScrollState()
    val density = LocalDensity.current
    val total = (p.duration + 15.0).coerceAtLeast(30.0)
    val widthDp = with(density) { (total * pxPerSec).toFloat().toDp() }
    val drag = remember { DragState() }
    // fingers are less precise than a mouse
    val snapPx = if (state.platform.isDesktop) 8f else 22f
    val tol = { with(density) { snapPx.dp.toPx() } / pxPerSec.toDouble() }

    LaunchedEffect(state.time, state.playing) {
        if (state.playing) {
            val x = (state.time * pxPerSec).toInt()
            if (x < scroll.value || x > scroll.value + scroll.viewportSize - 60) scroll.scrollTo((x - 100).coerceAtLeast(0))
        }
    }

    Surface(modifier.pressFocus(state), color = MaterialTheme.colorScheme.surfaceContainerLow) {
        Column {
            TimelineToolbar(state, p)
            val headerWidth = if (isCompact()) 84.dp else 128.dp
            Minimap(state, p, total, pxPerSec, scroll, Modifier.fillMaxWidth().padding(start = headerWidth).height(minimapHeight))
            val lanes = rulerHeight + laneHeight * Layers.names.size
            Row(Modifier.fillMaxWidth().weight(1f).verticalScroll(rememberScrollState()).height(lanes)) {
                Column(Modifier.width(headerWidth).padding(top = rulerHeight)) {
                    Layers.names.indices.forEach { TrackHeader(state, p.track(it), compact = headerWidth < 100.dp) }
                }
                Box(Modifier.weight(1f).fillMaxHeight().horizontalScroll(scroll)) {
                    Box(Modifier.width(widthDp).fillMaxHeight()) {
                        Ruler(state, total, pxPerSec, drag, tol)
                        Column(Modifier.padding(top = rulerHeight)) {
                            Layers.names.indices.forEach { layer ->
                                Box(
                                    Modifier.height(laneHeight).fillMaxWidth()
                                        .background(if (layer % 2 == 0) MaterialTheme.colorScheme.surfaceContainer else MaterialTheme.colorScheme.surfaceContainerLow)
                                        .pointerInput(pxPerSec) {
                                            detectTapGestures { o -> state.select(null); state.seek(o.x / pxPerSec.toDouble()) }
                                        },
                                ) {
                                    val track = p.track(layer)
                                    p.items.filter { it.layer == layer }.forEach { item -> key(item.id) { TimelineItem(state, p, item, track, pxPerSec, drag, tol) } }
                                }
                            }
                        }
                        // past the end: shaded, so it's clear nothing there is in the video
                        val endX = with(density) { (p.duration * pxPerSec).toFloat().toDp() }
                        Box(Modifier.offset(x = endX).fillMaxHeight().fillMaxWidth().background(MaterialTheme.colorScheme.scrim.copy(alpha = 0.12f)))
                        EndMarker(state, p, pxPerSec, drag, tol)
                        drag.guide?.let { g ->
                            val gx = with(density) { (g * pxPerSec).toFloat().toDp() }
                            Box(Modifier.offset(x = gx).width(1.dp).fillMaxHeight().background(MaterialTheme.colorScheme.tertiary))
                        }
                        val x = with(density) { (state.time * pxPerSec).toFloat().toDp() }
                        Box(Modifier.offset(x = x - 1.dp).width(2.dp).fillMaxHeight().background(MaterialTheme.colorScheme.error))
                        Box(Modifier.offset(x = x - 6.dp).size(12.dp).clip(RoundedCornerShape(bottomStart = 6.dp, bottomEnd = 6.dp)).background(MaterialTheme.colorScheme.error))
                    }
                }
            }
        }
    }
}

@Composable
private fun TimelineToolbar(state: AppState, p: Project) {
    Row(Modifier.fillMaxWidth().height(40.dp).padding(horizontal = 8.dp), verticalAlignment = Alignment.CenterVertically) {
        Text("タイムライン", style = MaterialTheme.typography.labelLarge, modifier = Modifier.padding(start = 8.dp, end = 12.dp))
        Text(
            formatTime(state.time) + " / " + formatTime(p.duration),
            style = MaterialTheme.typography.labelMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        Spacer(Modifier.weight(1f))
        val n = state.selectedIds().size
        if (n > 1) AssistChip(onClick = { state.select(null) }, label = { Text("$n 件選択中") }, modifier = Modifier.padding(end = 4.dp))
        IconButton(onClick = { state.addMarker() }) { Icon(Icons.Filled.BookmarkAdd, "マーカーを付ける") }
        if (!isCompact()) FilterChip(
            selected = state.config.ripple,
            onClick = { state.toggleRipple() },
            label = { Text("詰める") },
            modifier = Modifier.padding(end = 4.dp),
        )
        FilterChip(
            selected = state.snapEnabled,
            onClick = { state.snapEnabled = !state.snapEnabled },
            label = { Text("スナップ") },
            modifier = Modifier.padding(end = 4.dp),
        )
        FilterChip(
            selected = p.settings.endLock != null,
            onClick = { state.setEndLock(if (p.settings.endLock != null) null else p.duration) },
            label = { Text(if (p.settings.endLock != null) "長さ固定 ${formatTime(p.settings.endLock)}" else "長さ自動") },
            leadingIcon = { Icon(if (p.settings.endLock != null) Icons.Filled.Lock else Icons.Filled.LockOpen, null, Modifier.size(16.dp)) },
        )
        IconButton(onClick = { state.tlZoom = (state.tlZoom / 1.4f).coerceAtLeast(8f) }) { Icon(Icons.Filled.ZoomOut, "縮小") }
        IconButton(onClick = { state.tlZoom = (state.tlZoom * 1.4f).coerceAtMost(800f) }) { Icon(Icons.Filled.ZoomIn, "拡大") }
    }
}

@Composable
private fun Ruler(state: AppState, total: Double, pxPerSec: Float, drag: DragState, tol: () -> Double) {
    val density = LocalDensity.current
    val step = when {
        pxPerSec > 200 -> 0.5
        pxPerSec > 60 -> 1.0
        pxPerSec > 20 -> 5.0
        else -> 10.0
    }
    // the playhead can be scrubbed from the ruler and snaps like everything else
    fun scrub(px: Float) {
        val raw = (px / pxPerSec).toDouble().coerceAtLeast(0.0)
        val (t, g) = if (state.altHeld) raw to null else state.snap(raw, emptySet(), tol(), includePlayhead = false)
        drag.guide = g
        state.seek(t)
    }
    Box(
        Modifier.fillMaxWidth().height(rulerHeight)
            .pointerInput(pxPerSec) { detectTapGestures { o -> scrub(o.x) } }
            .pointerInput(pxPerSec) {
                var x = 0f
                detectDragGestures(
                    onDragStart = { o -> x = o.x; if (state.playing) state.stop(); scrub(x) },
                    onDragEnd = { drag.guide = null },
                    onDragCancel = { drag.guide = null },
                ) { c, d -> c.consume(); x += d.x; scrub(x) }
            },
    ) {
        var t = 0.0
        while (t < total) {
            val x = with(density) { (t * pxPerSec).toFloat().toDp() }
            Text(
                formatTime(t).substringBefore('.'),
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.offset(x = x + 3.dp, y = 3.dp),
            )
            Box(Modifier.offset(x = x).width(1.dp).height(rulerHeight).background(MaterialTheme.colorScheme.outlineVariant))
            t += step
        }
        state.project?.markers?.forEach { m ->
            val x = with(density) { (m.t * pxPerSec).toFloat().toDp() }
            Row(
                Modifier.offset(x = x - 5.dp).height(rulerHeight).pointerHoverIcon(PointerIcon.Hand).pointerInput(m) { detectTapGestures { state.editMarker = m } },
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Icon(Icons.Filled.Bookmark, m.text.ifBlank { "マーカー" }, Modifier.size(14.dp), tint = Color(m.color.r, m.color.g, m.color.b))
                if (m.text.isNotBlank()) Text(m.text, style = MaterialTheme.typography.labelSmall, maxLines = 1, modifier = Modifier.clip(RoundedCornerShape(4.dp)).background(MaterialTheme.colorScheme.surfaceContainerHighest).padding(horizontal = 3.dp))
            }
        }
        // scene markers on the ruler
        state.project?.items?.filter { it.kind is ItemKind.Scene }?.forEach { s ->
            val x = with(density) { (s.start * pxPerSec).toFloat().toDp() }
            Box(Modifier.offset(x = x - 3.dp, y = 14.dp).size(6.dp).clip(RoundedCornerShape(3.dp)).background(MaterialTheme.colorScheme.primary))
        }
    }
}

@Composable
private fun EndMarker(state: AppState, p: Project, pxPerSec: Float, drag: DragState, tol: () -> Double) {
    val density = LocalDensity.current
    var dx by remember { mutableStateOf<Double?>(null) }
    val end = dx ?: p.duration
    val x = with(density) { (end * pxPerSec).toFloat().toDp() }
    val locked = p.settings.endLock != null
    val col = if (locked) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.outline
    Box(Modifier.offset(x = x - 1.dp).width(2.dp).fillMaxHeight().background(col))
    // the flag at the top can be dragged to fix the video length
    Box(
        Modifier.offset(x = x - 10.dp).size(20.dp, rulerHeight)
            .clip(RoundedCornerShape(bottomStart = 8.dp, bottomEnd = 8.dp))
            .background(col)
            .pointerHoverIcon(PointerIcon.Hand)
            .pointerInput(pxPerSec, p.duration) {
                var raw = 0.0
                detectDragGestures(
                    onDragStart = { raw = p.duration },
                    onDragEnd = {
                        dx?.let { state.setEndLock(it) }
                        dx = null; drag.guide = null
                    },
                    onDragCancel = { dx = null; drag.guide = null },
                ) { c, d ->
                    c.consume()
                    raw = (raw + d.x / pxPerSec).coerceAtLeast(0.5)
                    val (t, g) = if (state.altHeld) raw to null else state.snap(raw, emptySet(), tol(), excludeEnd = true)
                    dx = t; drag.guide = g
                }
            }
            .pointerInput(locked) { detectTapGestures { state.setEndLock(if (locked) null else p.duration) } },
        contentAlignment = Alignment.Center,
    ) {
        Icon(if (locked) Icons.Filled.Lock else Icons.Filled.LockOpen, if (locked) "長さ固定を解除" else "長さを固定", tint = MaterialTheme.colorScheme.surface, modifier = Modifier.size(12.dp))
    }
}

@Composable
private fun TimelineItem(state: AppState, p: Project, item: Item, track: Track, pxPerSec: Float, drag: DragState, tol: () -> Double) {
    val density = LocalDensity.current
    val sel = item.id == state.selected || item.id in state.selection
    val moving = item.id in drag.ids
    val resizing = drag.resizeId == item.id
    val start = when {
        resizing -> drag.resizeStart
        moving -> item.start + drag.dx
        else -> item.start
    }
    val dur = if (resizing) drag.resizeEnd - drag.resizeStart else item.duration
    val yShift = if (moving) with(density) { (drag.dLayer * laneHeight.toPx()) } else 0f
    val x = (start * pxPerSec).toFloat()
    val w = with(density) { (dur * pxPerSec).toFloat().coerceAtLeast(6f).toDp() }
    val color = itemColor(p, item)
    val outside = item.start >= p.duration - 1e-6
    val off = track.hidden && !item.hasSound || track.muted && item.hasSound && item.kind !is ItemKind.Video || track.hidden && track.muted
    val key = waveKey(item)
    if (item.hasSound && item.duration * pxPerSec > 24) LaunchedEffect(key, state.busy == null) { state.loadWaveform(item) }
    val handle = if (state.platform.isDesktop) 6.dp else 14.dp

    Box(
        Modifier
            .offset { IntOffset(x.roundToInt(), yShift.roundToInt()) }
            .width(w)
            .fillMaxHeight()
            .padding(vertical = 2.dp)
            .clip(RoundedCornerShape(8.dp))
            .background(color.copy(alpha = if (off) 0.2f else if (sel) 0.95f else if (outside) 0.35f else 0.72f))
            .then(if (sel) Modifier.border(2.dp, MaterialTheme.colorScheme.onSurface, RoundedCornerShape(8.dp)) else Modifier)
            .pointerInput(item.id) {
                detectTapGestures(
                    onTap = {
                        val add = state.ctrlHeld || state.shiftHeld
                        state.select(item.id, additive = add)
                        if (!add) state.seek(item.start + 0.01)
                    },
                    // touch: long-press adds to the selection
                    onLongPress = { state.select(item.id, additive = true) },
                )
            }
            .pointerInput(item.id, item.start, item.layer, pxPerSec, track.locked) {
                if (track.locked) return@pointerInput
                var raw = 0.0
                var rawY = 0f
                detectDragGestures(
                    onDragStart = {
                        if (item.id !in state.selection && item.id != state.selected) state.select(item.id)
                        // items on locked tracks stay where they are
                        drag.ids = state.selectedIds().filter { id -> p.items.firstOrNull { it.id == id }?.let { !p.track(it.layer).locked } == true }.toSet()
                        raw = 0.0; rawY = 0f
                        drag.dx = 0.0; drag.dLayer = 0
                    },
                    onDragEnd = {
                        val ids = drag.ids.toList()
                        val dx = drag.dx
                        val dl = drag.dLayer
                        drag.ids = emptySet(); drag.dx = 0.0; drag.dLayer = 0; drag.guide = null
                        state.moveItems(ids, dx, dl)
                    },
                    onDragCancel = { drag.ids = emptySet(); drag.dx = 0.0; drag.dLayer = 0; drag.guide = null },
                ) { change, d ->
                    change.consume()
                    raw += d.x / pxPerSec
                    rawY += d.y
                    val group = p.items.filter { it.id in drag.ids }
                    val minStart = group.minOfOrNull { it.start } ?: item.start
                    var delta = raw.coerceAtLeast(-minStart)
                    drag.guide = null
                    if (!state.altHeld && state.snapEnabled) {
                        // snap whichever edge of the dragged item is closest to a snap point
                        val (s1, g1) = state.snap(item.start + delta, drag.ids, tol())
                        val (e1, g2) = state.snap(item.end + delta, drag.ids, tol())
                        when {
                            g1 != null && (g2 == null || kotlin.math.abs(s1 - item.start - delta) <= kotlin.math.abs(e1 - item.end - delta)) -> { delta = s1 - item.start; drag.guide = g1 }
                            g2 != null -> { delta = e1 - item.end; drag.guide = g2 }
                        }
                        delta = delta.coerceAtLeast(-minStart)
                    }
                    drag.dx = delta
                    // only a single non-line item may change lanes (lines live on the speech lane)
                    drag.dLayer = if (drag.ids.size == 1 && item.kind !is ItemKind.Line) {
                        (rawY / laneHeight.toPx()).roundToInt().coerceIn(-item.layer, Layers.names.lastIndex - item.layer)
                    } else 0
                }
            },
        contentAlignment = Alignment.CenterStart,
    ) {
        state.waveforms[key]?.takeIf { it.isNotEmpty() }?.let { peaks ->
            androidx.compose.foundation.Canvas(Modifier.fillMaxSize()) {
                val n = peaks.size
                val step = size.width / n
                for (i in 0 until n) {
                    val h = (peaks[i] * size.height).coerceAtLeast(1f)
                    drawRect(Color.White.copy(alpha = 0.35f), androidx.compose.ui.geometry.Offset(i * step, size.height - h), androidx.compose.ui.geometry.Size((step * 0.8f).coerceAtLeast(1f), h))
                }
            }
        }
        Text(
            (if (item.extra.group != null) "🔗" else "") + itemLabel(p, item),
            color = Color.White,
            style = MaterialTheme.typography.labelSmall,
            maxLines = 1,
            overflow = TextOverflow.Clip,
            modifier = Modifier.padding(horizontal = 8.dp),
        )
        if (item.keyframes.isNotEmpty()) {
            // keyframe diamonds
            item.keyframes.forEach { k ->
                val kx = with(density) { (k.t * pxPerSec).toFloat().toDp() }
                Box(Modifier.offset(x = kx - 3.dp, y = 8.dp).size(6.dp).clip(RoundedCornerShape(1.dp)).background(Color.White.copy(alpha = 0.9f)))
            }
        }
        if (sel && resizable(item) && !track.locked) {
            for (left in listOf(true, false)) {
                Box(
                    Modifier
                        .align(if (left) Alignment.CenterStart else Alignment.CenterEnd)
                        .width(handle).fillMaxHeight()
                        .background(Color.White.copy(alpha = 0.35f))
                        .pointerHoverIcon(PointerIcon.Crosshair)
                        .pointerInput(item.id, item.start, item.duration, pxPerSec, left) {
                            var s = 0.0
                            var e = 0.0
                            detectDragGestures(
                                onDragStart = {
                                    s = item.start; e = item.end
                                    drag.resizeId = item.id; drag.resizeStart = s; drag.resizeEnd = e
                                },
                                onDragEnd = {
                                    val ns = drag.resizeStart
                                    val ne = drag.resizeEnd
                                    drag.resizeId = null; drag.guide = null
                                    state.resizeItem(item, ns, ne - ns)
                                },
                                onDragCancel = { drag.resizeId = null; drag.guide = null },
                            ) { c, d ->
                                c.consume()
                                if (left) s += d.x / pxPerSec else e += d.x / pxPerSec
                                val raw = if (left) s else e
                                val (t, g) = if (state.altHeld) raw to null else state.snap(raw, setOf(item.id), tol())
                                drag.guide = g
                                if (left) drag.resizeStart = t.coerceIn(0.0, drag.resizeEnd - 0.1)
                                else drag.resizeEnd = t.coerceAtLeast(drag.resizeStart + 0.1)
                            }
                        },
                )
            }
        }
    }
}

/** Any press inside gives keyboard focus back to the editor (so Space / S / Delete work after typing). */
fun Modifier.pressFocus(state: AppState): Modifier = pointerInput(Unit) {
    awaitPointerEventScope {
        while (true) {
            val ev = awaitPointerEvent(androidx.compose.ui.input.pointer.PointerEventPass.Initial)
            if (ev.type == androidx.compose.ui.input.pointer.PointerEventType.Press) state.focusEditor()
        }
    }
}

/** Name and switches of one track. */
@Composable
private fun TrackHeader(state: AppState, t: Track, compact: Boolean) {
    var menu by remember { mutableStateOf(false) }
    var rename by remember { mutableStateOf(false) }
    val cs = MaterialTheme.colorScheme
    val sound = t.layer in listOf(Layers.LINE, Layers.BGM, Layers.SE, Layers.VIDEO)
    val picture = t.layer != Layers.BGM && t.layer != Layers.SE
    val name = t.name.ifBlank { Layers.names[t.layer] }
    Box(Modifier.height(laneHeight).fillMaxWidth()) {
        Row(Modifier.fillMaxSize().padding(start = 8.dp), verticalAlignment = Alignment.CenterVertically) {
            Text(name, Modifier.weight(1f).clickable { menu = true }, style = MaterialTheme.typography.labelMedium, color = if (t.solo) cs.primary else cs.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
            @Composable
            fun toggle(on: Boolean, icon: androidx.compose.ui.graphics.vector.ImageVector, label: String, next: Track) {
                if (compact && !on) return
                Icon(icon, label, Modifier.size(20.dp).clip(RoundedCornerShape(6.dp)).clickable { state.setTrack(next) }.padding(3.dp), tint = if (on) cs.error else cs.outline)
            }
            if (picture) toggle(t.hidden, if (t.hidden) Icons.Filled.VisibilityOff else Icons.Filled.Visibility, if (t.hidden) "${name}を表示" else "${name}を隠す", t.copy(hidden = !t.hidden))
            if (sound) toggle(t.muted, if (t.muted) Icons.AutoMirrored.Filled.VolumeOff else Icons.AutoMirrored.Filled.VolumeUp, if (t.muted) "${name}の音を出す" else "${name}をミュート", t.copy(muted = !t.muted))
            toggle(t.locked, if (t.locked) Icons.Filled.Lock else Icons.Filled.LockOpen, if (t.locked) "${name}のロックを外す" else "${name}をロック", t.copy(locked = !t.locked))
        }
        DropdownMenu(menu, onDismissRequest = { menu = false }) {
            @Composable
            fun entry(label: String, on: Boolean, next: Track) = DropdownMenuItem(
                text = { Text(label) }, leadingIcon = { if (on) Icon(Icons.Filled.Check, null) }, onClick = { menu = false; state.setTrack(next) },
            )
            DropdownMenuItem(text = { Text("名前を変える") }, leadingIcon = { Icon(Icons.Filled.Edit, null) }, onClick = { menu = false; rename = true })
            if (picture) entry("隠す", t.hidden, t.copy(hidden = !t.hidden))
            if (sound) entry("ミュート", t.muted, t.copy(muted = !t.muted))
            if (sound) entry("この音だけ聞く（ソロ）", t.solo, t.copy(solo = !t.solo))
            entry("ロック（動かせなくする）", t.locked, t.copy(locked = !t.locked))
        }
    }
    if (rename) {
        var text by remember { mutableStateOf(t.name) }
        AlertDialog(
            onDismissRequest = { rename = false },
            title = { Text("トラックの名前") },
            text = { OutlinedTextField(text, { text = it }, placeholder = { Text(Layers.names[t.layer]) }, singleLine = true) },
            confirmButton = { Button(onClick = { state.setTrack(t.copy(name = text.trim())); rename = false }) { Text("保存") } },
            dismissButton = { TextButton(onClick = { rename = false }) { Text("キャンセル") } },
        )
    }
}

/** The whole video in one thin strip; the frame shows what the timeline displays. */
@Composable
private fun Minimap(state: AppState, p: Project, total: Double, pxPerSec: Float, scroll: ScrollState, modifier: Modifier) {
    val cs = MaterialTheme.colorScheme
    val bars = p.items.filter { it.kind !is ItemKind.Visibility }.map { it to itemColor(p, it) }
    fun jump(x: Float, w: Float) {
        val t = x / w * total
        val to = (t * pxPerSec - scroll.viewportSize / 2).toInt().coerceIn(0, scroll.maxValue)
        state.scopeLaunch { scroll.scrollTo(to) }
    }
    androidx.compose.foundation.Canvas(
        modifier.background(cs.surfaceContainerHighest)
            .pointerInput(total, pxPerSec) { detectTapGestures { jump(it.x, size.width.toFloat()) } }
            .pointerInput(total, pxPerSec) { detectDragGestures { c, _ -> c.consume(); jump(c.position.x, size.width.toFloat()) } },
    ) {
        val k = (size.width / total).toFloat()
        val row = size.height / Layers.names.size
        for ((it, c) in bars) drawRect(c, androidx.compose.ui.geometry.Offset(it.start.toFloat() * k, it.layer * row), androidx.compose.ui.geometry.Size((it.duration.toFloat() * k).coerceAtLeast(1.5f), row))
        val a = scroll.value / pxPerSec * k
        val w = scroll.viewportSize / pxPerSec * k
        drawRect(cs.primary.copy(alpha = 0.15f), androidx.compose.ui.geometry.Offset(a, 0f), androidx.compose.ui.geometry.Size(w, size.height))
        drawRect(cs.primary, androidx.compose.ui.geometry.Offset(a, 0f), androidx.compose.ui.geometry.Size(w, size.height), style = androidx.compose.ui.graphics.drawscope.Stroke(2f))
        drawRect(cs.error, androidx.compose.ui.geometry.Offset(state.time.toFloat() * k - 1f, 0f), androidx.compose.ui.geometry.Size(2f, size.height))
    }
}
