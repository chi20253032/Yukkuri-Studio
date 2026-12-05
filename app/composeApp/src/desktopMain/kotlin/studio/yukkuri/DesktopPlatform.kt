package studio.yukkuri

import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asComposeImageBitmap
import androidx.compose.ui.graphics.painter.BitmapPainter
import androidx.compose.ui.graphics.painter.Painter
import com.sun.jna.Library
import com.sun.jna.Native
import com.sun.jna.Pointer
import org.jetbrains.skia.Bitmap
import org.jetbrains.skia.ColorAlphaType
import org.jetbrains.skia.ColorType
import org.jetbrains.skia.Image
import org.jetbrains.skia.ImageInfo
import studio.yukkuri.data.NativeCore
import studio.yukkuri.data.PlatformApi
import java.awt.Desktop
import java.awt.FileDialog
import java.awt.Frame
import java.io.File
import javax.swing.JFileChooser
import javax.swing.UIManager

private interface YkLib : Library {
    fun yk_init(dataDir: String): Int
    fun yk_call(json: String): Pointer
    fun yk_free(p: Pointer)
    fun yk_render(t: Double, w: Int, h: Int, out: ByteArray): Int
}

/** Locates yukkuri_core.dll next to the app (jpackage resources dir) or via YK_CORE_LIB. */
object DesktopCore : NativeCore {
    private val lib: YkLib by lazy {
        val resDir = System.getProperty("compose.application.resources.dir")
        val candidates = listOfNotNull(
            System.getenv("YK_CORE_LIB"),
            resDir?.let { File(it, System.mapLibraryName("yukkuri_core")).path },
            File(System.mapLibraryName("yukkuri_core")).absolutePath,
            File("../core/target/release/" + System.mapLibraryName("yukkuri_core")).absolutePath,
            File("../../core/target/release/" + System.mapLibraryName("yukkuri_core")).absolutePath,
        )
        val path = candidates.firstOrNull { File(it).exists() } ?: error("yukkuri_core が見つかりません: $candidates")
        System.setProperty("jna.encoding", "UTF-8")
        resDir?.let { if (System.getenv("YK_RESOURCES") == null) System.setProperty("yk.resources", it) }
        Native.load(path, YkLib::class.java, mapOf(Library.OPTION_STRING_ENCODING to "UTF-8"))
    }

    override fun init(dataDir: String) {
        lib.yk_init(dataDir)
    }

    override fun call(json: String): String {
        val p = lib.yk_call(json)
        return try {
            p.getString(0, "UTF-8")
        } finally {
            lib.yk_free(p)
        }
    }

    override fun render(t: Double, w: Int, h: Int, out: ByteArray): Int = lib.yk_render(t, w, h, out)
}

object DesktopPlatform : PlatformApi {
    init {
        runCatching { UIManager.setLookAndFeel(UIManager.getSystemLookAndFeelClassName()) }
    }

    override val isDesktop = true
    override val core: NativeCore = DesktopCore

    override fun dataDir(): String {
        val base = System.getenv("APPDATA") ?: (System.getProperty("user.home") + "/.config")
        return File(base, "YukkuriStudio").apply { mkdirs() }.path
    }

    private val isWindows = System.getProperty("os.name").lowercase().contains("win")

    /** Windows 10/11 Common Item Dialog via the Rust core (rfd). null = cancelled, throws = unavailable. */
    private suspend fun nativePick(mode: String, title: String, extensions: List<String>, defaultName: String?): String? =
        kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO) {
            val req = kotlinx.serialization.json.buildJsonObject {
                put("cmd", kotlinx.serialization.json.JsonPrimitive("pick_file"))
                put("mode", kotlinx.serialization.json.JsonPrimitive(mode))
                put("title", kotlinx.serialization.json.JsonPrimitive(title))
                put("extensions", kotlinx.serialization.json.JsonArray(extensions.map { kotlinx.serialization.json.JsonPrimitive(it) }))
                if (defaultName != null) put("default_name", kotlinx.serialization.json.JsonPrimitive(defaultName))
            }
            val r = studio.yukkuri.data.YkJson.parseToJsonElement(DesktopCore.call(req.toString())) as kotlinx.serialization.json.JsonObject
            if ((r["ok"] as? kotlinx.serialization.json.JsonPrimitive)?.content != "true") error("native dialog unavailable")
            (r["path"] as? kotlinx.serialization.json.JsonPrimitive)?.takeIf { it.isString }?.content
        }

    override suspend fun pickOpen(title: String, extensions: List<String>): String? {
        if (isWindows) runCatching { return nativePick("open", title, extensions, null) }
        val d = FileDialog(null as Frame?, title, FileDialog.LOAD)
        d.setFilenameFilter { _, name -> extensions.any { name.lowercase().endsWith(".$it") } }
        if (System.getProperty("os.name").lowercase().contains("win")) d.file = extensions.joinToString(";") { "*.$it" }
        d.isVisible = true
        return d.file?.let { File(d.directory, it).path }
    }

    override suspend fun pickSave(title: String, defaultName: String, extension: String): String? {
        if (isWindows) runCatching {
            val p = nativePick("save", title, listOf(extension), defaultName) ?: return null
            return if (p.lowercase().endsWith(".$extension")) p else "$p.$extension"
        }
        val d = FileDialog(null as Frame?, title, FileDialog.SAVE)
        d.file = defaultName
        d.isVisible = true
        val f = d.file ?: return null
        val path = File(d.directory, f).path
        return if (path.lowercase().endsWith(".$extension")) path else "$path.$extension"
    }

    override suspend fun pickDirectory(title: String): String? {
        if (isWindows) runCatching { return nativePick("folder", title, emptyList(), null) }
        val c = JFileChooser().apply {
            dialogTitle = title
            fileSelectionMode = JFileChooser.DIRECTORIES_ONLY
        }
        return if (c.showOpenDialog(null) == JFileChooser.APPROVE_OPTION) c.selectedFile.path else null
    }

    override fun reveal(path: String) {
        val f = File(path)
        runCatching {
            if (System.getProperty("os.name").lowercase().contains("win")) {
                Runtime.getRuntime().exec(arrayOf("explorer.exe", "/select,", f.absolutePath))
            } else {
                Desktop.getDesktop().open(if (f.isDirectory) f else f.parentFile)
            }
        }
    }

    override fun rgbaToImage(bytes: ByteArray, w: Int, h: Int): ImageBitmap {
        val bmp = Bitmap()
        bmp.allocPixels(ImageInfo(w, h, ColorType.RGBA_8888, ColorAlphaType.UNPREMUL))
        bmp.installPixels(bytes)
        return bmp.asComposeImageBitmap()
    }

    override fun loadImage(path: String): ImageBitmap? = runCatching {
        Image.makeFromEncoded(File(path).readBytes()).toComposeImageBitmapCompat()
    }.getOrNull()

    override fun now(): Long = System.currentTimeMillis()

    override fun openUrl(url: String) {
        if (!url.startsWith("https://")) return
        runCatching { Desktop.getDesktop().browse(java.net.URI(url)) }
    }

    override fun launchInstaller(path: String) {
        val f = File(path)
        if (!f.isFile) return
        runCatching {
            ProcessBuilder(f.absolutePath).start()
            kotlin.system.exitProcess(0)
        }
    }

    override fun copyText(text: String) {
        runCatching {
            java.awt.Toolkit.getDefaultToolkit().systemClipboard.setContents(java.awt.datatransfer.StringSelection(text), null)
        }
    }

    fun appIcon(): Painter? = runCatching {
        val stream = DesktopPlatform::class.java.getResourceAsStream("/icon.png") ?: return null
        BitmapPainter(Image.makeFromEncoded(stream.readBytes()).toComposeImageBitmapCompat())
    }.getOrNull()
}

private fun Image.toComposeImageBitmapCompat(): ImageBitmap = Bitmap.makeFromImage(this).asComposeImageBitmap()
