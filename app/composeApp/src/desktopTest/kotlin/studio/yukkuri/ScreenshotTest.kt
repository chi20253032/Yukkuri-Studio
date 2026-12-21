package studio.yukkuri

import androidx.compose.ui.graphics.asSkiaBitmap
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.isRoot
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.runDesktopComposeUiTest
import org.jetbrains.skia.EncodedImageFormat
import org.jetbrains.skia.Image
import org.junit.Test
import androidx.compose.ui.test.onAllNodesWithContentDescription
import studio.yukkuri.data.*
import studio.yukkuri.ui.*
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

        // ---- new in 3.0 ----
        runOnUiThread { s.showPalette = true }
        shot("10-palette")
        runOnUiThread { s.showPalette = false; s.showScriptView = true }
        shot("11-script-view")
        runOnUiThread { s.showScriptView = false; s.addShape(ShapeKind.BarChart) }
        waitUntil(timeoutMillis = 10_000) { s.project!!.items.any { it.kind is ItemKind.Shape } }
        runOnUiThread { s.setMarker(Marker("", 3.0, "ここで驚く", Rgba(230, 60, 60))) }
        waitUntil(timeoutMillis = 10_000) { s.project!!.markers.size == 1 }
        val shape = s.project!!.items.first { it.kind is ItemKind.Shape }
        runOnUiThread { s.select(shape.id); s.seek(shape.start + 1.0) }
        shot("12-shape-marker")
        // the accent editor needs a voice that supports it
        runOnUiThread {
            s.project!!.character("marisa")!!.let { c ->
                s.run("update_character", mapOf("character" to enc(c.copy(voice = c.voice.copy(engine = VoiceEngineKind.Builtin)))))
            }
        }
        waitUntil(timeoutMillis = 10_000) { s.project!!.character("marisa")!!.voice.engine == VoiceEngineKind.Builtin }
        runOnUiThread { s.select(s.project!!.lines[0].id) }
        waitUntil(timeoutMillis = 10_000) { s.waveforms.isNotEmpty() }
        shot("13-line-inspector")
        runCatching { onAllNodesWithContentDescription("開く")[0].performScrollTo().performClick() }
        Thread.sleep(800)
        waitForIdle()
        onNodeWithText("自動に戻す").performScrollTo()
        shot("14-accent")
        runOnUiThread { s.showHistory = true }
        shot("15-history")
        runOnUiThread { s.showHistory = false; s.showSounds = true }
        shot("16-sounds")
        runOnUiThread { s.showSounds = false; s.showExport = true }
        shot("17-export")
        runOnUiThread { s.showExport = false; s.showBundle = true }
        shot("18-bundle")
        runOnUiThread { s.showBundle = false; s.showShortcuts = true }
        shot("19-shortcuts")
        runOnUiThread { s.showShortcuts = false; s.showImport = true }
        shot("20-import")
        runOnUiThread { s.showImport = false; s.showMic = true }
        shot("21-mic")
        runOnUiThread { s.showMic = false }
        runOnUiThread {
            s.select(null)
            s.guideStep = 2
            s.aiOpen = true
            s.setPending(AiResult(explanation = "", script = "x", hunks = listOf(
                Hunk(line = 3, removed = listOf("reimu: なんだか難しそうね…"), added = listOf("reimu(surprised): なんだか難しそうね…", "@se \"builtin:jajan\""), reason = "驚いた表情と効果音で、つかみを強くします"),
                Hunk(line = 8, removed = emptyList(), added = listOf("@telop \"量子ビットとは？\" duration=3"), reason = "はじめて出る言葉をテロップで見せます"),
            )))
            s.aiAccepted = setOf(0)
        }
        shot("23-ai-cards")
        runOnUiThread {
            s.clearPending(); s.aiOpen = false; s.guideStep = 0
            s.aiVariants = "冒頭" to listOf(AiVariant(title = "いきなり問いかけ", script = "", reason = "最初の3秒で引き込みます", lines = listOf(listOf("reimu", "ねえ、今のパソコンの限界って知ってる？"))))
        }
        shot("24-variants")
        runOnUiThread { s.aiVariants = null; s.runLint() }
        waitUntil(timeoutMillis = 10_000) { s.showFindings != null }
        shot("25-lint")
        runOnUiThread { s.showFindings = null }
    }
}
