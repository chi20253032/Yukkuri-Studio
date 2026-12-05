package studio.yukkuri

import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Window
import androidx.compose.ui.window.application
import androidx.compose.ui.window.rememberWindowState
import studio.yukkuri.ui.App
import studio.yukkuri.ui.AppState

fun main(args: Array<String>) {
    if (runInstallerMode(args)) return
    editor()
}

private fun editor() = application {
    var state: AppState? = null
    Window(
        onCloseRequest = {
            state?.let { s -> if (s.project != null && s.dirty) runCatching { s.core.callBlocking("autosave") } }
            exitApplication()
        },
        title = "Yukkuri Studio",
        state = rememberWindowState(size = DpSize(1600.dp, 960.dp)),
        icon = DesktopPlatform.appIcon(),
    ) {
        window.minimumSize = java.awt.Dimension(1200, 720)
        App(DesktopPlatform) { state = it }
    }
}
