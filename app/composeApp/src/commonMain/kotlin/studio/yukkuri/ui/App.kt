package studio.yukkuri.ui

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Snackbar
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Surface
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import studio.yukkuri.data.PlatformApi

@Composable
fun App(platform: PlatformApi, stateHolder: (AppState) -> Unit = {}) {
    val scope = rememberCoroutineScope()
    val state = remember { AppState(platform, scope).also(stateHolder) }
    var settings by remember { mutableStateOf(false) }
    val snack = remember { SnackbarHostState() }
    LaunchedEffect(state.messages.size) {
        while (state.messages.isNotEmpty()) {
            val m = state.messages.removeAt(0)
            snack.showSnackbar(m)
        }
    }
    YukkuriTheme(state.config.theme) {
        Surface(Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.surface) {
            Box(Modifier.fillMaxSize()) {
                AnimatedContent(
                    targetState = state.screen,
                    transitionSpec = { (slideInHorizontally { it / 8 } + fadeIn()) togetherWith fadeOut() },
                ) { s ->
                    when (s) {
                        Screen.Home -> HomeScreen(state) { settings = true }
                        Screen.Editor -> EditorScreen(state) { settings = true }
                    }
                }
                SnackbarHost(snack, Modifier.align(Alignment.BottomCenter).padding(bottom = 96.dp)) { Snackbar(it) }
            }
            if (settings) SettingsDialog(state) { settings = false }
        }
    }
}
