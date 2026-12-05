package studio.yukkuri.data

import androidx.compose.ui.graphics.ImageBitmap

/** Native Rust core (yukkuri-core) — C ABI loaded with JNA on every platform. */
interface NativeCore {
    fun init(dataDir: String)
    fun call(json: String): String
    fun render(t: Double, w: Int, h: Int, out: ByteArray): Int
}

/** Platform services the UI needs (file pickers etc). */
interface PlatformApi {
    val isDesktop: Boolean
    val core: NativeCore
    fun dataDir(): String
    suspend fun pickOpen(title: String, extensions: List<String>): String?
    suspend fun pickSave(title: String, defaultName: String, extension: String): String?
    suspend fun pickDirectory(title: String): String?
    fun reveal(path: String)
    fun rgbaToImage(bytes: ByteArray, w: Int, h: Int): ImageBitmap
    fun loadImage(path: String): ImageBitmap?
    fun now(): Long
    /** Open a web page in the browser. */
    fun openUrl(url: String) {}
    /** Run a downloaded installer (desktop) and quit the app. */
    fun launchInstaller(path: String) {}
    /** Put text on the system clipboard. */
    fun copyText(text: String) {}
}

expect fun platform(): PlatformApi
