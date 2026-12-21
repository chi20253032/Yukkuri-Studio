package studio.yukkuri

import android.content.ContentValues
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.net.Uri
import android.os.Environment
import android.provider.MediaStore
import android.provider.OpenableColumns
import android.system.Os
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.core.content.FileProvider
import androidx.documentfile.provider.DocumentFile
import com.sun.jna.Library
import com.sun.jna.Native
import com.sun.jna.Pointer
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import studio.yukkuri.data.NativeCore
import studio.yukkuri.data.PlatformApi
import java.io.File
import java.nio.ByteBuffer

private interface YkLib : Library {
    fun yk_init(dataDir: String): Int
    fun yk_call(json: String): Pointer
    fun yk_free(p: Pointer)
    fun yk_render(t: Double, w: Int, h: Int, out: ByteArray): Int
}

object AndroidCore : NativeCore {
    private val lib: YkLib by lazy { Native.load("yukkuri_core", YkLib::class.java, mapOf(Library.OPTION_STRING_ENCODING to "UTF-8")) }
    override fun init(dataDir: String) {
        lib.yk_init(dataDir)
    }
    override fun call(json: String): String {
        val p = lib.yk_call(json)
        return try { p.getString(0, "UTF-8") } finally { lib.yk_free(p) }
    }
    override fun render(t: Double, w: Int, h: Int, out: ByteArray): Int = lib.yk_render(t, w, h, out)
}

/**
 * Android implementation. Files picked through the Storage Access Framework are copied into the
 * app's private storage, because the Rust core works with plain paths.
 */
object AndroidPlatform : PlatformApi {
    private lateinit var activity: ComponentActivity
    private var pending: CompletableDeferred<Uri?>? = null
    private lateinit var openDoc: androidx.activity.result.ActivityResultLauncher<Array<String>>
    private lateinit var openTree: androidx.activity.result.ActivityResultLauncher<Uri?>

    fun attach(a: ComponentActivity) {
        activity = a
        openDoc = a.registerForActivityResult(ActivityResultContracts.OpenDocument()) { pending?.complete(it) }
        openTree = a.registerForActivityResult(ActivityResultContracts.OpenDocumentTree()) { pending?.complete(it) }
        // bundled rounded font for subtitles
        val fontDir = File(a.filesDir, "fonts").apply { mkdirs() }
        runCatching {
            a.assets.list("fonts")?.forEach { name ->
                val f = File(fontDir, name)
                if (!f.exists()) a.assets.open("fonts/$name").use { i -> f.outputStream().use { i.copyTo(it) } }
                if (name.endsWith(".ttf") || name.endsWith(".otf")) Os.setenv("YK_FONT", f.path, true)
            }
        }
        Os.setenv("YK_RESOURCES", a.filesDir.path, true)
    }

    override val isDesktop = false
    override val core: NativeCore = AndroidCore

    override fun dataDir(): String = activity.filesDir.path

    private fun mimeFor(ext: String) = when (ext) {
        "png" -> "image/png"; "jpg", "jpeg" -> "image/jpeg"; "webp" -> "image/webp"
        "mp3" -> "audio/mpeg"; "wav" -> "audio/wav"; "ogg" -> "audio/ogg"; "m4a" -> "audio/mp4"; "flac" -> "audio/flac"
        else -> "*/*"
    }

    private fun displayName(uri: Uri): String =
        activity.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { c ->
            if (c.moveToFirst()) c.getString(0) else null
        } ?: (uri.lastPathSegment ?: "file")

    override suspend fun pickOpen(title: String, extensions: List<String>): String? {
        val d = CompletableDeferred<Uri?>()
        pending = d
        withContext(Dispatchers.Main) { openDoc.launch(extensions.map(::mimeFor).distinct().toTypedArray()) }
        val uri = d.await() ?: return null
        return withContext(Dispatchers.IO) {
            val dir = File(activity.filesDir, "imports").apply { mkdirs() }
            val out = File(dir, displayName(uri))
            activity.contentResolver.openInputStream(uri)?.use { i -> out.outputStream().use { i.copyTo(it) } }
            out.path
        }
    }

    override suspend fun pickSave(title: String, defaultName: String, extension: String): String? {
        val dir = if (extension == "ykproj") File(activity.filesDir, "projects") else activity.getExternalFilesDir(Environment.DIRECTORY_MOVIES)!!
        dir.mkdirs()
        val name = defaultName.replace(Regex("[\\\\/:*?\"<>|]"), "_")
        return File(dir, if (name.endsWith(".$extension")) name else "$name.$extension").path
    }

    override suspend fun pickDirectory(title: String): String? {
        val d = CompletableDeferred<Uri?>()
        pending = d
        withContext(Dispatchers.Main) { openTree.launch(null) }
        val uri = d.await() ?: return null
        return withContext(Dispatchers.IO) {
            val tree = DocumentFile.fromTreeUri(activity, uri) ?: return@withContext null
            val dest = File(activity.filesDir, "folders/" + (tree.name ?: "dir")).apply { mkdirs() }
            fun copy(doc: DocumentFile, to: File) {
                doc.listFiles().forEach { f ->
                    if (f.isDirectory) copy(f, File(to, f.name ?: "d").apply { mkdirs() })
                    else activity.contentResolver.openInputStream(f.uri)?.use { i -> File(to, f.name ?: "f").outputStream().use { i.copyTo(it) } }
                }
            }
            copy(tree, dest)
            dest.path
        }
    }

    /** For exported videos: publish to the gallery (Movies/YukkuriStudio) and open the share sheet. */
    override fun reveal(path: String) {
        val f = File(path)
        if (!f.exists()) return
        if (f.extension.lowercase() in listOf("mp4", "mov", "webm")) {
            runCatching {
                val values = ContentValues().apply {
                    put(MediaStore.Video.Media.DISPLAY_NAME, f.name)
                    put(MediaStore.Video.Media.MIME_TYPE, "video/mp4")
                    put(MediaStore.Video.Media.RELATIVE_PATH, Environment.DIRECTORY_MOVIES + "/YukkuriStudio")
                }
                val uri = activity.contentResolver.insert(MediaStore.Video.Media.EXTERNAL_CONTENT_URI, values)
                if (uri != null) {
                    activity.contentResolver.openOutputStream(uri)?.use { o -> f.inputStream().use { it.copyTo(o) } }
                    Toast.makeText(activity, "ギャラリーの Movies/YukkuriStudio に保存しました", Toast.LENGTH_LONG).show()
                }
            }
        }
        runCatching {
            val uri = FileProvider.getUriForFile(activity, "studio.yukkuri.files", f)
            val send = Intent(Intent.ACTION_SEND).apply {
                type = when (f.extension.lowercase()) {
                    "ykproj" -> "application/json"; "ykpack" -> "application/zip"; "gif" -> "image/gif"; "png" -> "image/png"; "wav" -> "audio/wav"
                    else -> "video/mp4"
                }
                putExtra(Intent.EXTRA_STREAM, uri)
                addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
            }
            activity.startActivity(Intent.createChooser(send, "共有"))
        }
    }

    override fun rgbaToImage(bytes: ByteArray, w: Int, h: Int): ImageBitmap {
        val bmp = Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888)
        bmp.copyPixelsFromBuffer(ByteBuffer.wrap(bytes))
        return bmp.asImageBitmap()
    }

    override fun loadImage(path: String): ImageBitmap? = runCatching { BitmapFactory.decodeFile(path)?.asImageBitmap() }.getOrNull()

    override fun now(): Long = System.currentTimeMillis()

    override fun openUrl(url: String) {
        if (!url.startsWith("https://")) return
        runCatching { activity.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url))) }
    }

    override fun copyText(text: String) {
        runCatching {
            val cm = activity.getSystemService(android.content.ClipboardManager::class.java)
            cm.setPrimaryClip(android.content.ClipData.newPlainText("Yukkuri Studio", text))
        }
    }
}
