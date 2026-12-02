package studio.yukkuri

import androidx.compose.ui.graphics.asSkiaBitmap
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.runDesktopComposeUiTest
import org.jetbrains.skia.EncodedImageFormat
import org.jetbrains.skia.Image
import org.junit.Test
import studio.yukkuri.data.Expression
import studio.yukkuri.ui.App
import studio.yukkuri.ui.AppState
import java.io.File

/** Renders the main screens to PNG (build/screenshots) for documentation. */
class ScreenshotTest {
    @OptIn(ExperimentalTestApi::class)
    @Test
    fun captureScreens() = runDesktopComposeUiTest(1600, 960) {
        val lib = System.getenv("YK_CORE_LIB") ?: return@runDesktopComposeUiTest
        if (!File(lib).exists()) return@runDesktopComposeUiTest
        val out = File("build/screenshots").apply { mkdirs() }
        fun shot(name: String) {
            waitForIdle()
            Thread.sleep(800)
            waitForIdle()
            val bmp = onRoot().captureToImage().asSkiaBitmap()
            val png = Image.makeFromBitmap(bmp).encodeToData(EncodedImageFormat.PNG)!!.bytes
            File(out, "$name.png").writeBytes(png)
        }
        var state: AppState? = null
        setContent { App(DesktopPlatform) { state = it } }
        waitUntil(timeoutMillis = 10_000) { state?.info != null }
        shot("1-home")

        val s = state!!
        s.newProject("explainer", "量子コンピュータを3分で解説")
        waitUntil(timeoutMillis = 10_000) { s.project != null }
        val lines = listOf(
            Triple("marisa", Expression.Smug, "今日は{量子|りょうし}コンピュータを解説するぜ！"),
            Triple("reimu", Expression.Surprised, "なんだか難しそうね…"),
            Triple("marisa", Expression.Happy, "大丈夫だぜ、ゆっくり説明していくからな。"),
            Triple("reimu", Expression.Happy, "ゆっくりしていってね！"),
        )
        for ((c, e, t) in lines) {
            val before = s.project!!.lines.size
            s.inputCharacter = c
            s.inputExpression = e
            s.selected = null
            s.addLine(t)
            waitUntil(timeoutMillis = 20_000) { s.project!!.lines.size == before + 1 && s.busy == null }
        }
        s.selected = null
        s.seek(s.project!!.lines[1].start + 0.4)
        waitUntil(timeoutMillis = 10_000) { s.preview != null }
        shot("2-editor")

        runOnUiThread {
            s.selected = s.project!!.lines[0].id
            s.seek(s.project!!.lines[0].start + 0.6)
        }
        shot("3-editor-inspector")

        runOnUiThread {
            s.selected = null
            s.aiOpen = true
        }
        s.aiChat.add(studio.yukkuri.data.ChatMessage("user", "量子コンピュータを霊夢と魔理沙が3分で解説する動画を作って"))
        s.aiChat.add(
            studio.yukkuri.data.ChatMessage(
                "assistant",
                "導入・量子ビット・まとめの3シーン構成にしました。\n```ykscript\n@scene \"導入\" transition=fade\n@telop \"量子コンピュータとは？\" duration=3\nmarisa(smug, emphasis=\"量子\"): 今日は{量子|りょうし}コンピュータを解説するぜ！\nreimu(surprised): なんだか難しそうね…\n```",
            ),
        )
        runOnUiThread { s.aiPendingScript = "@scene \"導入\"" }
        shot("4-ai-cocreate")
    }
}
