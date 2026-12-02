package studio.yukkuri

import androidx.compose.ui.graphics.asSkiaBitmap
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.isRoot
import androidx.compose.ui.test.onAllNodes
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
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
            val roots = onAllNodes(isRoot()).fetchSemanticsNodes().size
            // with a dialog open there are two roots (window + dialog): capture the topmost one
            val bmp = onAllNodes(isRoot())[roots - 1].captureToImage().asSkiaBitmap()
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
        runOnUiThread {
            s.aiPendingScript = "@scene \"導入\""
            s.aiPartial = true
            s.aiPolish = true
            s.aiPendingDiff = listOf(
                listOf("=", "@scene \"導入\" transition=fade"),
                listOf("-", "reimu: なんだか難しそうね…"),
                listOf("+", "reimu(surprised): えっ、なんだか難しそうね…"),
                listOf("+", "@telop \"量子ビットとは？\" duration=3"),
            )
        }
        shot("4-ai-cocreate")

        // ---- new in 1.1 ----
        runOnUiThread { s.aiOpen = false; s.aiPendingScript = null; s.aiPendingDiff = emptyList() }
        // video clip (generated with the bundled ffmpeg)
        val ff = System.getenv("YK_FFMPEG")
        if (ff != null && File(ff).exists()) {
            val clip = File(out, "clip.mp4")
            ProcessBuilder(ff, "-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=640x360:rate=30:duration=6", "-f", "lavfi", "-i", "sine=frequency=330:duration=6", "-shortest", "-pix_fmt", "yuv420p", clip.path)
                .inheritIO().start().waitFor()
            runOnUiThread { s.time = 0.2; s.addVideoToTimeline(clip.path) }
            waitUntil(timeoutMillis = 20_000) { s.project!!.items.any { it.kind is studio.yukkuri.data.ItemKind.Video } }
            runOnUiThread {
                s.selected = s.project!!.items.first { it.kind is studio.yukkuri.data.ItemKind.Video }.id
                s.seek(1.5)
            }
            Thread.sleep(1500)
            shot("5-video-clip")
            clip.delete()
        }
        runOnUiThread { s.selected = null; s.showProjectSettings = true }
        runCatching { onNodeWithText("字幕の背景", substring = true).performScrollTo() }
        shot("6-subtitle-settings")
        runOnUiThread { s.showProjectSettings = false }

        runOnUiThread { s.showRecorder = true }
        shot("7-recorder")
        runOnUiThread { s.showRecorder = false }

        runOnUiThread { s.missingFiles = listOf("D:\\素材\\bgm\\calm.mp3", "D:\\素材\\images\\quantum.png") }
        shot("8-relink")
        runOnUiThread { s.missingFiles = emptyList() }

        runOnUiThread { s.settingsTab = 3; s.showSettings = true }
        shot("9-settings-gpu")
        runOnUiThread { s.showSettings = false; s.settingsTab = 0 }
    }
}
