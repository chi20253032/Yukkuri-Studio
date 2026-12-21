package studio.yukkuri

import androidx.compose.ui.input.key.Key
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createComposeRule
import org.junit.Rule
import studio.yukkuri.ui.App
import studio.yukkuri.ui.*
import java.io.File
import org.junit.Test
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
        val field = rule.onAllNodes(hasSetTextAction()).onFirst()
        field.performTextInput("ゆっくりしていってね")
        field.performKeyInput { pressKey(Key.Enter) }
        rule.waitUntil(20_000) { state?.project?.lines?.size == 1 }
        assertEquals("ゆっくりしていってね", (state!!.project!!.lines[0].kind as studio.yukkuri.data.ItemKind.Line).text)
        rule.onNodeWithText("霊夢: ゆっくりしていってね", substring = true).assertExists()

        // Ctrl+K opens the palette even while typing; the command it finds is started with Enter
        rule.onAllNodes(hasSetTextAction()).onFirst().performKeyInput { withKeyDown(Key.CtrlLeft) { pressKey(Key.K) } }
        rule.waitUntil(5_000) { state!!.showPalette }
        rule.waitForIdle()
        rule.onNode(hasSetTextAction() and hasAnyAncestor(isDialog())).performTextInput("台本ビュー")
        rule.waitForIdle()
        rule.onNode(hasSetTextAction() and hasAnyAncestor(isDialog())).performKeyInput { pressKey(Key.Enter) }
        rule.waitUntil(5_000) { state!!.showScriptView && !state!!.showPalette }
        rule.runOnIdle { state!!.showScriptView = false }

        // two more lines, then the first one moves behind the last
        for (t in listOf("二番目", "三番目")) {
            val n = state!!.project!!.lines.size
            rule.runOnIdle { state!!.selected = null; state!!.addLine(t) }
            rule.waitUntil(20_000) { state!!.project!!.lines.size == n + 1 && state!!.busy == null }
        }
        val first = state!!.project!!.lines[0].id
        rule.runOnIdle { state!!.moveLine(first, null) }
        rule.waitUntil(10_000) { state!!.project!!.lines.last().id == first }
        rule.runOnIdle { state!!.undo() }
        rule.waitUntil(10_000) { state!!.project!!.lines.first().id == first }
    }
}
