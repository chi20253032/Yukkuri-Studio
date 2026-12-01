package studio.yukkuri

import androidx.compose.ui.input.key.Key
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createComposeRule
import org.junit.Rule
import studio.yukkuri.ui.App
import studio.yukkuri.ui.AppState
import java.io.File
import kotlin.test.Test
import kotlin.test.assertEquals

/** End-to-end UI test: Home → new project → type a line in the bottom bar → Enter → it is on the timeline. */
class UiTest {
    @get:Rule
    val rule = createComposeRule()

    @OptIn(ExperimentalTestApi::class)
    @Test
    fun typeLineAndPressEnter() {
        val lib = System.getenv("YK_CORE_LIB") ?: return
        if (!File(lib).exists()) return
        var state: AppState? = null
        rule.setContent { App(DesktopPlatform) { state = it } }
        rule.onNodeWithText("新規プロジェクト").performClick()
        rule.waitUntil(10_000) { state?.project != null }
        rule.waitForIdle()
        val field = rule.onNode(hasSetTextAction() and hasText("セリフを入力", substring = true))
        field.performTextInput("ゆっくりしていってね")
        field.performKeyInput { pressKey(Key.Enter) }
        rule.waitUntil(20_000) { state?.project?.lines?.size == 1 }
        assertEquals("ゆっくりしていってね", (state!!.project!!.lines[0].kind as studio.yukkuri.data.ItemKind.Line).text)
        rule.onNodeWithText("霊夢: ゆっくりしていってね", substring = true).assertExists()
    }
}
