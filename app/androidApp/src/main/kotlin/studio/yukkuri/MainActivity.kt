package studio.yukkuri

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.OnBackPressedCallback
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.ui.Modifier
import studio.yukkuri.ui.App
import studio.yukkuri.ui.AppState
import studio.yukkuri.ui.Screen

class MainActivity : ComponentActivity() {
    private var state: AppState? = null

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        AndroidPlatform.attach(this)
        // Back from the editor returns to Home instead of closing the app.
        onBackPressedDispatcher.addCallback(this, object : OnBackPressedCallback(true) {
            override fun handleOnBackPressed() {
                val s = state
                if (s != null && s.screen == Screen.Editor) {
                    s.goHome()
                } else {
                    isEnabled = false
                    onBackPressedDispatcher.onBackPressed()
                    isEnabled = true
                }
            }
        })
        setContent {
            Box(Modifier.fillMaxSize().safeDrawingPadding()) { App(AndroidPlatform) { state = it } }
        }
    }

    override fun onStop() {
        super.onStop()
        // Android may kill the process in the background: persist unsaved work.
        state?.let { s -> if (s.project != null && s.dirty) runCatching { s.core.callBlocking("autosave") } }
    }
}
