package studio.yukkuri.ui

import androidx.compose.runtime.Composable
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.unit.dp

/** True on phones / narrow windows (< 900dp wide). */
@Composable
fun isCompact(): Boolean {
    val w = LocalWindowInfo.current.containerSize.width
    return with(LocalDensity.current) { w.toDp() } < 900.dp
}
