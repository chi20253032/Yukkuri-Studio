package studio.yukkuri.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.PointerIcon
import androidx.compose.ui.input.pointer.pointerHoverIcon
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import studio.yukkuri.data.*
import kotlin.math.abs
import kotlin.math.roundToInt

/** Current base scale of a visual item (keyframe at the playhead wins). */
private fun baseScale(it: Item, t: Double): Float {
    if (it.keyframes.isNotEmpty()) {
        val lt = t - it.start
        return (it.keyframes.lastOrNull { k -> k.t <= lt + 1e-6 } ?: it.keyframes.first()).scale
    }
    return when (val k = it.kind) {
        is ItemKind.Image -> k.scale
        is ItemKind.Video -> k.scale
        else -> 1f
    }
}

/**
 * Click / drag / scale visual items directly on the preview.
 * Coordinates: [ItemBox] is in project pixels; the image is letter-boxed (Fit) inside this box.
 */
@Composable
fun PreviewOverlay(state: AppState, modifier: Modifier = Modifier) {
    val p = state.project ?: return
    if (state.playing) return
    BoxWithConstraints(modifier.pressFocus(state)) {
        val density = LocalDensity.current
        val bw = with(density) { maxWidth.toPx() }
        val bh = with(density) { maxHeight.toPx() }
        val pw = p.settings.width.toFloat().coerceAtLeast(1f)
        val ph = p.settings.height.toFloat().coerceAtLeast(1f)
        val s = minOf(bw / pw, bh / ph)
        val ox = (bw - pw * s) / 2f
        val oy = (bh - ph * s) / 2f
        var live by remember { mutableStateOf<Triple<String, Offset2, Float>?>(null) } // id, moved px (project), scale ratio
        var guideX by remember { mutableStateOf(false) }
        var guideY by remember { mutableStateOf(false) }

        // tap on empty area: deselect
        Box(Modifier.fillMaxSize().pointerInput(Unit) { detectTapGestures { state.select(null) } })

        if (guideX) Box(Modifier.offset { IntOffset((ox + pw * s / 2).roundToInt(), oy.roundToInt()) }.width(1.dp).height(with(density) { (ph * s).toDp() }).background(Color(0xFFFF4081)))
        if (guideY) Box(Modifier.offset { IntOffset(ox.roundToInt(), (oy + ph * s / 2).roundToInt()) }.height(1.dp).width(with(density) { (pw * s).toDp() }).background(Color(0xFFFF4081)))

        for (b in state.boxes) {
            val item = p.items.find { it.id == b.id } ?: continue
            val sel = item.id == state.selected || item.id in state.selection
            val l = live?.takeIf { it.first == b.id }
            val cx = b.cx + (l?.second?.x ?: 0f)
            val cy = b.cy + (l?.second?.y ?: 0f)
            val ratio = l?.third ?: 1f
            val w = b.w * ratio
            val h = b.h * ratio
            val left = ox + (cx - w / 2) * s
            val top = oy + (cy - h / 2) * s
            val wDp = with(density) { (w * s).toDp() }
            val hDp = with(density) { (h * s).toDp() }
            Box(
                Modifier
                    .offset { IntOffset(left.roundToInt(), top.roundToInt()) }
                    .size(wDp.coerceAtLeast(12.dp), hDp.coerceAtLeast(12.dp))
                    .rotate(b.rotation)
                    .then(if (sel) Modifier.border(2.dp, MaterialTheme.colorScheme.primary) else Modifier)
                    .pointerHoverIcon(PointerIcon.Hand)
                    .pointerInput(b.id) { detectTapGestures { state.select(b.id, additive = state.ctrlHeld || state.shiftHeld) } }
                    .pointerInput(b.id, b.cx, b.cy) {
                        var acc = Offset2(0f, 0f)
                        detectDragGestures(
                            onDragStart = { state.select(b.id); acc = Offset2(0f, 0f); live = Triple(b.id, acc, 1f) },
                            onDragEnd = {
                                val d = live?.second ?: Offset2(0f, 0f)
                                live = null; guideX = false; guideY = false
                                val nx = ((b.cx + d.x) / pw).coerceIn(-0.5f, 1.5f)
                                val ny = ((b.cy + d.y) / ph).coerceIn(-0.5f, 1.5f)
                                state.placeItem(item, nx, ny, null)
                            },
                            onDragCancel = { live = null; guideX = false; guideY = false },
                        ) { c, d ->
                            c.consume()
                            acc = Offset2(acc.x + d.x / s, acc.y + d.y / s)
                            var dx = acc.x
                            var dy = acc.y
                            // snap to the centre lines (Alt: free)
                            val tol = 10f / s
                            guideX = false; guideY = false
                            if (!state.altHeld && state.snapEnabled) {
                                if (abs(b.cx + dx - pw / 2) < tol) { dx = pw / 2 - b.cx; guideX = true }
                                if (abs(b.cy + dy - ph / 2) < tol) { dy = ph / 2 - b.cy; guideY = true }
                            }
                            live = Triple(b.id, Offset2(dx, dy), 1f)
                        }
                    },
            ) {
                if (sel && b.kind != "telop") {
                    // corner handle: drag to scale around the centre
                    val hs = if (state.platform.isDesktop) 12.dp else 24.dp
                    Box(
                        Modifier.align(androidx.compose.ui.Alignment.BottomEnd).offset(hs / 2, hs / 2).size(hs)
                            .clip(CircleShape).background(MaterialTheme.colorScheme.primary)
                            .border(2.dp, Color.White, CircleShape)
                            .pointerHoverIcon(PointerIcon.Crosshair)
                            .pointerInput(b.id, b.w, b.h) {
                                var r = 1f
                                detectDragGestures(
                                    onDragStart = { r = 1f; live = Triple(b.id, Offset2(0f, 0f), 1f) },
                                    onDragEnd = {
                                        val ratio2 = live?.third ?: 1f
                                        live = null
                                        val x = b.cx / pw
                                        val y = b.cy / ph
                                        state.placeItem(item, x, y, (baseScale(item, state.time) * ratio2).coerceIn(0.02f, 10f))
                                    },
                                    onDragCancel = { live = null },
                                ) { c, d ->
                                    c.consume()
                                    // diagonal distance from the centre drives the ratio
                                    val half = maxOf(b.w, b.h) / 2f * s
                                    r = (r + (d.x + d.y) / 2f / half).coerceIn(0.05f, 20f)
                                    live = Triple(b.id, Offset2(0f, 0f), r)
                                }
                            },
                    )
                }
            }
        }
    }
}

data class Offset2(val x: Float, val y: Float)
