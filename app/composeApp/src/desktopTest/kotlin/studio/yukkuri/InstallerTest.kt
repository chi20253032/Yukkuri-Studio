package studio.yukkuri

import androidx.compose.ui.graphics.asSkiaBitmap
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.runDesktopComposeUiTest
import org.jetbrains.skia.EncodedImageFormat
import org.jetbrains.skia.Image
import org.junit.Test
import studio.yukkuri.ui.YukkuriTheme
import java.io.File
import kotlin.test.assertTrue

/** Setup UI: renders, options expand, and installing copies the app and reports progress. */
class InstallerTest {
    @OptIn(ExperimentalTestApi::class)
    @Test
    fun setupScreens() = runDesktopComposeUiTest(720, 640) {
        val out = File("build/screenshots").apply { mkdirs() }
        fun shot(name: String) {
            waitForIdle()
            val png = Image.makeFromBitmap(onRoot().captureToImage().asSkiaBitmap()).encodeToData(EncodedImageFormat.PNG)!!.bytes
            File(out, "$name.png").writeBytes(png)
        }
        setContent { YukkuriTheme("light") { SetupScreen(File(".")) {} } }
        onNodeWithText("インストール").assertExists()
        shot("installer-1")
        onNodeWithText("オプション").performClick()
        onNodeWithText("インストール先").assertExists()
        onNodeWithText("インストール").assertExists()
        shot("installer-2-options")
    }

    @Test
    fun onlyTheAppAndItsHelpersAreClosed() {
        val dir = "C:\\Users\\a\\AppData\\Local\\Programs\\YukkuriStudio"
        fun hit(p: String) = Installer.belongsToApp(p, dir)
        assertTrue(hit("$dir\\YukkuriStudio.exe"))
        assertTrue(hit("$dir\\app\\resources\\ffmpeg.exe"))
        assertTrue(hit("C:\\Program Files\\YukkuriStudio\\YukkuriStudio.exe"))
        assertTrue(!hit("C:\\Users\\a\\AppData\\Local\\Temp\\YukkuriStudioSetup-12\\YukkuriStudio.exe"))
        assertTrue(!hit("C:\\Users\\a\\Downloads\\YukkuriStudio-Setup-3.0.1.exe"))
        assertTrue(!hit("C:\\ffmpeg\\ffmpeg.exe"))
        assertTrue(!hit("${dir}2\\other.exe"))
    }

    @Test
    fun installCopiesFilesWithProgress() {
        val src = kotlin.io.path.createTempDirectory("yk-src").toFile()
        File(src, "app/resources").mkdirs()
        File(src, "YukkuriStudio.exe").writeText("exe")
        File(src, "app/resources/a.txt").writeText("x".repeat(1000))
        val dst = kotlin.io.path.createTempDirectory("yk-dst").toFile()
        File(dst, "app/stale.txt").apply { parentFile.mkdirs(); writeText("old"); setWritable(false) }
        File(dst, "YukkuriStudio.exe").apply { writeText("old"); setWritable(false) }
        if (!System.getProperty("os.name").lowercase().contains("win")) return
        val seen = mutableListOf<Float>()
        Installer.install(src, dst, desktop = false, startMenu = false) { p, _ -> seen += p }
        assertTrue(File(dst, "app/resources/a.txt").exists())
        assertTrue(!File(dst, "app/stale.txt").exists())
        assertTrue(File(dst, "YukkuriStudio.exe").readText() == "exe")
        assertTrue(seen.last() == 1f)
        Runtime.getRuntime().exec(arrayOf("reg", "delete", "HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\YukkuriStudio", "/f")).waitFor()
    }
}
