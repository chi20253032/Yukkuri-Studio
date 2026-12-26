package studio.yukkuri

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.*
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Window
import androidx.compose.ui.window.WindowPosition
import androidx.compose.ui.window.application
import androidx.compose.ui.window.rememberWindowState
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import studio.yukkuri.ui.YukkuriTheme
import java.io.File
import java.nio.file.Files
import java.nio.file.StandardCopyOption

/**
 * Setup / uninstall UI (Material 3 Expressive). The setup bootstrapper (Rust, `yukkuri-setup`) unpacks
 * the app into a temp folder and starts it with `--setup <dir>`; the installed app is removed with `--uninstall`.
 * Per-user install: no administrator rights needed.
 */
object Installer {
    const val APP = "YukkuriStudio"
    private const val UNINSTALL_KEY = "HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\YukkuriStudio"
    val version: String get() = System.getProperty("yk.version") ?: "1.0.0"

    fun defaultDir(): File = File(System.getenv("LOCALAPPDATA") ?: System.getProperty("user.home"), "Programs\\$APP")

    /** The folder holding the running app (…\YukkuriStudio containing YukkuriStudio.exe). */
    fun runningAppDir(): File? {
        val res = System.getProperty("compose.application.resources.dir") ?: return null
        // <app>\app\resources -> <app>
        return File(res).parentFile?.parentFile
    }

    private val logFile = File(System.getProperty("java.io.tmpdir"), "YukkuriStudioSetup.log")
    fun log(msg: String) = runCatching { logFile.appendText("${java.time.LocalTime.now()} $msg\n", Charsets.UTF_8) }

    /** Runs a command with no stdin, output to a temp file and a hard timeout (a stuck helper must never hang setup). */
    private fun run(vararg cmd: String, timeoutSec: Long = 90): String = runCatching {
        val out = File.createTempFile("yk-run", ".txt")
        try {
            log("run ${cmd.take(3).joinToString(" ")}")
            val p = ProcessBuilder(*cmd).redirectErrorStream(true)
                .redirectInput(ProcessBuilder.Redirect.from(nullFile()))
                .redirectOutput(out).start()
            if (!p.waitFor(timeoutSec, java.util.concurrent.TimeUnit.SECONDS)) {
                log("  timed out, killing")
                p.descendants().forEach { it.destroyForcibly() }
                p.destroyForcibly()
            } else log("  exit ${p.exitValue()}")
            out.readText(Charsets.UTF_8)
        } finally {
            out.delete()
        }
    }.getOrDefault("")

    /** PowerShell via a temp .ps1 (UTF-8 BOM); the script's output is written as UTF-8 to a file and returned. */
    private fun ps(script: String): String {
        val f = File.createTempFile("yk-setup", ".ps1")
        val o = File.createTempFile("yk-setup", ".out")
        return try {
            f.writeText("\uFEFF& {\n$script\n} *>&1 | Out-File -LiteralPath '${q(o.path)}' -Encoding utf8\n", Charsets.UTF_8)
            run("powershell", "-NoProfile", "-NonInteractive", "-InputFormat", "None", "-ExecutionPolicy", "Bypass", "-File", f.path)
            o.readText(Charsets.UTF_8).removePrefix("\uFEFF")
        } finally {
            f.delete(); o.delete()
        }
    }

    private fun q(s: String) = s.replace("'", "''")

    /** Product codes of the old MSI-based (jpackage) install, if any. */
    fun legacyMsiCodes(): List<String> = ps(
        "Get-ItemProperty 'HKLM:\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\*','HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\*' -ErrorAction SilentlyContinue | " +
            "Where-Object { \$_.DisplayName -eq 'YukkuriStudio' -and \$_.PSChildName -like '{*' } | ForEach-Object { \$_.PSChildName }",
    ).lines().map { it.trim() }.filter { it.startsWith("{") }

    fun removeLegacy(codes: List<String>) {
        for (c in codes) run("msiexec", "/x", c, "/qb", "/norestart", timeoutSec = 600)
    }

    /** Is [path] an open Yukkuri Studio, or a helper (ffmpeg, voice bridge) started from the install folder [dir]? */
    internal fun belongsToApp(path: String, dir: String): Boolean {
        val p = path.replace('/', '\\').lowercase()
        // the setup itself runs as YukkuriStudio.exe from its temp folder
        if ("\\yukkuristudiosetup-" in p) return false
        return p.endsWith("\\yukkuristudio.exe") || p.startsWith(dir.replace('/', '\\').trimEnd('\\').lowercase() + "\\")
    }

    /** Open copies of the app (wherever installed) and helpers in [dir], without this process and its launcher. */
    fun openApps(dir: File): List<ProcessHandle> {
        val me = ProcessHandle.current()
        val own = generateSequence(me) { it.parent().orElse(null) }.take(8).map { it.pid() }.toSet()
        return ProcessHandle.allProcesses().toList().filter { h ->
            h.pid() !in own && h.info().command().map { belongsToApp(it, dir.absolutePath) }.orElse(false)
        }
    }

    /**
     * Closes the open app like its close button does, so unsaved work is auto-saved (offered again at the
     * next start). What is still there after [seconds] is ended.
     */
    fun closeApps(dir: File, seconds: Int = 20) {
        fun windows() = openApps(dir).filter { it.info().command().orElse("").endsWith("$APP.exe", ignoreCase = true) }
        val open = windows()
        if (open.isNotEmpty()) {
            log("close: asking ${open.map { it.pid() }}")
            ps("Get-Process -Id ${open.joinToString(",") { it.pid().toString() }} -ErrorAction SilentlyContinue | ForEach-Object { [void]\$_.CloseMainWindow() }")
            val end = System.currentTimeMillis() + seconds * 1000L
            while (windows().isNotEmpty() && System.currentTimeMillis() < end) Thread.sleep(300)
            log(if (windows().isEmpty()) "close: closed normally" else "close: still open")
        }
        openApps(dir).forEach { log("close: ending ${it.info().command().orElse("?")}"); it.destroyForcibly() }
        val end = System.currentTimeMillis() + 5000
        while (openApps(dir).isNotEmpty() && System.currentTimeMillis() < end) Thread.sleep(200)
    }

    /** Waits (up to [seconds]) for a closing app to release its files — the in-app updater quits right before setup starts. */
    fun waitUntilClosed(dir: File, seconds: Int = 15): Boolean {
        repeat(seconds * 2) {
            if (!isRunning(dir)) return true
            Thread.sleep(500)
        }
        return !isRunning(dir)
    }

    /** Copy with retries: antivirus scanners and a just-closed app hold files for a moment. */
    private fun copyRetry(from: File, to: File) {
        var last: Exception? = null
        repeat(20) { n ->
            try {
                if (to.exists()) {
                    // the launcher exe is read-only, and Windows refuses to replace such files
                    if (!to.canWrite()) { log("read-only: ${to.name}"); to.setWritable(true) }
                    // still refused: move the old file out of the way (removed below or by the next setup)
                    if (n >= 5) to.renameTo(File(to.path + ".${System.nanoTime()}.old"))
                }
                Files.copy(from.toPath(), to.toPath(), StandardCopyOption.REPLACE_EXISTING)
                return
            } catch (e: Exception) {
                last = e
                Thread.sleep(300)
            }
        }
        log("copy failed: $to: $last")
        throw IllegalStateException("ファイルを書き込めませんでした: ${to.name}（Yukkuri Studio やウイルス対策ソフトが使用中の可能性があります）", last)
    }

    fun isRunning(dir: File): Boolean {
        val exe = File(dir, "$APP.exe")
        if (!exe.exists()) return false
        // a running exe cannot be renamed
        val tmp = File(dir, "$APP.exe.lockcheck")
        return if (exe.renameTo(tmp)) { tmp.renameTo(exe); false } else true
    }

    fun install(src: File, dir: File, desktop: Boolean, startMenu: Boolean, onProgress: (Float, String) -> Unit) {
        onProgress(0f, "開いている Yukkuri Studio を閉じています")
        closeApps(dir)
        if (!waitUntilClosed(dir)) throw IllegalStateException("開いている Yukkuri Studio を閉じられませんでした。手動で終了してからもう一度お試しください。")
        val files = src.walkTopDown().filter { it.isFile }.toList()
        val total = files.sumOf { it.length() }.coerceAtLeast(1)
        // replace an older copy completely (removed files must not linger)
        if (dir.exists()) {
            onProgress(0f, "古いファイルを削除しています")
            for (old in listOf(File(dir, "app"), File(dir, "runtime"))) {
                old.walkTopDown().filter { it.isFile && !it.canWrite() }.forEach { it.setWritable(true) }
                old.deleteRecursively()
            }
            dir.listFiles { f -> f.name.endsWith(".old") }?.forEach { it.setWritable(true); it.delete() }
        }
        var done = 0L
        for (f in files) {
            val rel = f.relativeTo(src)
            val to = File(dir, rel.path)
            to.parentFile.mkdirs()
            copyRetry(f, to)
            done += f.length()
            onProgress(done.toFloat() / total * 0.95f, rel.path)
        }
        onProgress(0.96f, "ショートカットを作成しています")
        val exe = File(dir, "$APP.exe").path
        val lnk = StringBuilder("\$s=New-Object -ComObject WScript.Shell;")
        fun shortcut(path: String) {
            lnk.append("\$l=\$s.CreateShortcut('${q(path)}');\$l.TargetPath='${q(exe)}';\$l.WorkingDirectory='${q(dir.path)}';\$l.IconLocation='${q(exe)},0';\$l.Description='Yukkuri Studio';\$l.Save();")
        }
        val programs = File(System.getenv("APPDATA") ?: "", "Microsoft\\Windows\\Start Menu\\Programs")
        if (startMenu) shortcut(File(programs, "Yukkuri Studio.lnk").path)
        if (desktop) shortcut(File(ps("[Environment]::GetFolderPath('Desktop')").trim(), "Yukkuri Studio.lnk").path)
        if (startMenu || desktop) ps(lnk.toString())
        onProgress(0.98f, "アプリを登録しています")
        val sizeKb = (total / 1024).toString()
        fun reg(name: String, type: String, value: String) = run("reg", "add", UNINSTALL_KEY, "/v", name, "/t", type, "/d", value, "/f")
        reg("DisplayName", "REG_SZ", "Yukkuri Studio")
        reg("DisplayVersion", "REG_SZ", version)
        reg("Publisher", "REG_SZ", "Yukkuri Studio")
        reg("DisplayIcon", "REG_SZ", exe)
        reg("InstallLocation", "REG_SZ", dir.path)
        reg("UninstallString", "REG_SZ", "\"$exe\" --uninstall")
        reg("QuietUninstallString", "REG_SZ", "\"$exe\" --uninstall --silent")
        reg("EstimatedSize", "REG_DWORD", sizeKb)
        reg("NoModify", "REG_DWORD", "1")
        reg("NoRepair", "REG_DWORD", "1")
        onProgress(1f, "完了")
    }

    /** Removes shortcuts and the registry entry, then deletes the folder once this process has exited. */
    fun uninstall(dir: File, keepData: Boolean) {
        closeApps(dir)
        val programs = File(System.getenv("APPDATA") ?: "", "Microsoft\\Windows\\Start Menu\\Programs")
        File(programs, "Yukkuri Studio.lnk").delete()
        File(ps("[Environment]::GetFolderPath('Desktop')").trim(), "Yukkuri Studio.lnk").delete()
        run("reg", "delete", UNINSTALL_KEY, "/f")
        if (!keepData) File(System.getenv("APPDATA") ?: "", APP).deleteRecursively()
        val pid = ProcessHandle.current().pid()
        ProcessBuilder(
            "powershell", "-NoProfile", "-WindowStyle", "Hidden", "-Command",
            "Wait-Process -Id $pid -ErrorAction SilentlyContinue; Start-Sleep -Milliseconds 500; Remove-Item -LiteralPath '${q(dir.path)}' -Recurse -Force -ErrorAction SilentlyContinue",
        ).redirectInput(ProcessBuilder.Redirect.from(nullFile())).redirectOutput(ProcessBuilder.Redirect.DISCARD).redirectErrorStream(true).start()
    }

    private fun nullFile() = File(if (System.getProperty("os.name").lowercase().contains("win")) "NUL" else "/dev/null")

    fun launch(dir: File) {
        runCatching { ProcessBuilder(File(dir, "$APP.exe").path).directory(dir).redirectOutput(ProcessBuilder.Redirect.DISCARD).redirectErrorStream(true).start() }
    }
}

private enum class Step { Welcome, Working, Done, Error }

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun Hero(icon: androidx.compose.ui.graphics.vector.ImageVector?, spin: Boolean, small: Boolean = false) {
    val rot = if (spin) {
        val t = rememberInfiniteTransition()
        t.animateFloat(0f, 360f, infiniteRepeatable(tween(9000, easing = LinearEasing))).value
    } else 0f
    val size by animateDpAsState(if (small) 84.dp else 132.dp, MaterialTheme.motionScheme.defaultSpatialSpec())
    Box(contentAlignment = Alignment.Center, modifier = Modifier.size(size)) {
        Box(Modifier.fillMaxSize().rotate(rot).clip(MaterialShapes.Cookie9Sided.toShape()).background(MaterialTheme.colorScheme.primaryContainer))
        if (icon != null) {
            Icon(icon, null, tint = MaterialTheme.colorScheme.onPrimaryContainer, modifier = Modifier.size(56.dp))
        } else {
            val painter = DesktopPlatform.appIcon()
            if (painter != null) Image(painter, null, Modifier.size(size * 0.55f))
        }
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun Shell(content: @Composable ColumnScope.() -> Unit) {
    Surface(color = MaterialTheme.colorScheme.surfaceContainerLow, modifier = Modifier.fillMaxSize()) {
        Column(
            Modifier.fillMaxSize().padding(horizontal = 40.dp, vertical = 24.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(12.dp, Alignment.CenterVertically),
            content = content,
        )
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun SetupScreen(src: File, onExit: () -> Unit) {
    val scope = rememberCoroutineScope()
    var step by remember { mutableStateOf(Step.Welcome) }
    var dir by remember { mutableStateOf(Installer.defaultDir().path) }
    var desktop by remember { mutableStateOf(true) }
    var startMenu by remember { mutableStateOf(true) }
    var launch by remember { mutableStateOf(true) }
    var removeOld by remember { mutableStateOf(true) }
    var legacy by remember { mutableStateOf<List<String>>(emptyList()) }
    var options by remember { mutableStateOf(false) }
    var progress by remember { mutableStateOf(0f) }
    var current by remember { mutableStateOf("") }
    var error by remember { mutableStateOf("") }
    LaunchedEffect(Unit) { legacy = withContext(Dispatchers.IO) { Installer.legacyMsiCodes() } }
    var open by remember { mutableStateOf(false) }
    LaunchedEffect(step) {
        while (step == Step.Welcome) {
            open = withContext(Dispatchers.IO) { runCatching { Installer.openApps(File(dir)).isNotEmpty() }.getOrDefault(false) }
            kotlinx.coroutines.delay(1500)
        }
    }
    val shown by animateFloatAsState(progress, MaterialTheme.motionScheme.slowSpatialSpec())

    AnimatedContent(step, transitionSpec = { (fadeIn(tween(300)) + scaleIn(initialScale = 0.94f)) togetherWith fadeOut(tween(150)) }) { s ->
        when (s) {
            Step.Welcome -> Shell {
                Hero(null, spin = false, small = options)
                Text("Yukkuri Studio", style = if (options) MaterialTheme.typography.headlineMedium else MaterialTheme.typography.displaySmall, fontWeight = FontWeight.Bold)
                Text("バージョン ${Installer.version}", style = MaterialTheme.typography.titleMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                if (!options) Text("ゆっくり動画をかんたんに。管理者権限なしでインストールできます。", textAlign = TextAlign.Center, color = MaterialTheme.colorScheme.onSurfaceVariant)
                AnimatedVisibility(options) {
                    Card(colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerHigh), shape = MaterialTheme.shapes.extraLarge) {
                        Column(Modifier.padding(horizontal = 20.dp, vertical = 12.dp).widthIn(max = 520.dp), verticalArrangement = Arrangement.spacedBy(0.dp)) {
                            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                OutlinedTextField(dir, { dir = it }, label = { Text("インストール先") }, singleLine = true, modifier = Modifier.weight(1f))
                                FilledTonalIconButton(onClick = { scope.launch { DesktopPlatform.pickDirectory("インストール先")?.let { dir = File(it, Installer.APP).path } } }) {
                                    Icon(Icons.Filled.FolderOpen, "参照")
                                }
                            }
                            @Composable
                            fun opt(label: String, v: Boolean, set: (Boolean) -> Unit) = Row(verticalAlignment = Alignment.CenterVertically) {
                                Text(label, Modifier.weight(1f))
                                Switch(v, set)
                            }
                            opt("デスクトップにショートカット", desktop) { desktop = it }
                            opt("スタートメニューに追加", startMenu) { startMenu = it }
                            opt("完了後に起動", launch) { launch = it }
                            if (legacy.isNotEmpty()) opt("旧バージョン（MSI 版）を削除", removeOld) { removeOld = it }
                        }
                    }
                }
                if (open) Text(
                    "開いている Yukkuri Studio は自動で閉じます。編集中の内容は自動保存されます（書き出し中の動画は中止されます）。",
                    textAlign = TextAlign.Center, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.primary,
                )
                Spacer(Modifier.height(4.dp))
                Row(horizontalArrangement = Arrangement.spacedBy(ButtonGroupDefaults.ConnectedSpaceBetween)) {
                    OutlinedButton(onClick = { options = !options }, shapes = ButtonDefaults.shapes(), modifier = Modifier.heightIn(min = 56.dp)) {
                        Icon(if (options) Icons.Filled.ExpandLess else Icons.Filled.Tune, null)
                        Spacer(Modifier.width(8.dp))
                        Text("オプション")
                    }
                    Spacer(Modifier.width(12.dp))
                    Button(
                        onClick = {
                            val target = File(dir)
                            step = Step.Working
                            scope.launch {
                                val r = withContext(Dispatchers.IO) {
                                    runCatching {
                                        current = "開いている Yukkuri Studio を閉じています"
                                        Installer.closeApps(target)
                                        if (removeOld && legacy.isNotEmpty()) {
                                            current = "旧バージョンを削除しています"
                                            Installer.removeLegacy(legacy)
                                        }
                                        Installer.install(src, target, desktop, startMenu) { p, f -> progress = p; current = f }
                                    }
                                }
                                r.onSuccess { step = Step.Done }.onFailure {
                                    Installer.log("install failed: $it")
                                    error = (it.message ?: it.toString()) + "\n\n詳しい記録: " + File(System.getProperty("java.io.tmpdir"), "YukkuriStudioSetup.log").path
                                    step = Step.Error
                                }
                            }
                        },
                        shapes = ButtonDefaults.shapes(),
                        contentPadding = ButtonDefaults.contentPaddingFor(ButtonDefaults.MediumContainerHeight),
                        modifier = Modifier.heightIn(min = ButtonDefaults.MediumContainerHeight),
                    ) {
                        Icon(Icons.Filled.Download, null, Modifier.size(ButtonDefaults.iconSizeFor(ButtonDefaults.MediumContainerHeight)))
                        Spacer(Modifier.width(8.dp))
                        Text("インストール", style = ButtonDefaults.textStyleFor(ButtonDefaults.MediumContainerHeight))
                    }
                }
            }
            Step.Working -> Shell {
                LoadingIndicator(Modifier.size(96.dp))
                Text("インストールしています", style = MaterialTheme.typography.headlineMedium, fontWeight = FontWeight.Bold)
                LinearWavyProgressIndicator(progress = { shown }, modifier = Modifier.fillMaxWidth(0.8f).height(14.dp))
                Text("${(shown * 100).toInt()}%", style = MaterialTheme.typography.titleLarge, color = MaterialTheme.colorScheme.primary)
                Text(current, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1)
            }
            Step.Done -> Shell {
                Hero(Icons.Filled.Check, spin = true)
                Text("インストールが完了しました", style = MaterialTheme.typography.headlineMedium, fontWeight = FontWeight.Bold)
                Text("スタートメニューやデスクトップから起動できます。", color = MaterialTheme.colorScheme.onSurfaceVariant)
                Button(
                    onClick = { if (launch) Installer.launch(File(dir)); onExit() },
                    shapes = ButtonDefaults.shapes(),
                    modifier = Modifier.heightIn(min = ButtonDefaults.MediumContainerHeight),
                ) {
                    Icon(if (launch) Icons.Filled.RocketLaunch else Icons.Filled.Done, null)
                    Spacer(Modifier.width(8.dp))
                    Text(if (launch) "起動する" else "閉じる", style = MaterialTheme.typography.titleMedium)
                }
            }
            Step.Error -> Shell {
                Hero(Icons.Filled.ErrorOutline, spin = false)
                Text("インストールできませんでした", style = MaterialTheme.typography.headlineMedium, fontWeight = FontWeight.Bold)
                Text(error, textAlign = TextAlign.Center, color = MaterialTheme.colorScheme.error)
                Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    OutlinedButton(onClick = onExit, shapes = ButtonDefaults.shapes()) { Text("閉じる") }
                    Button(onClick = { step = Step.Welcome }, shapes = ButtonDefaults.shapes()) { Text("戻る") }
                }
            }
        }
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun UninstallScreen(dir: File, onExit: () -> Unit) {
    val scope = rememberCoroutineScope()
    var step by remember { mutableStateOf(Step.Welcome) }
    var keepData by remember { mutableStateOf(true) }
    AnimatedContent(step, transitionSpec = { (fadeIn(tween(300)) + scaleIn(initialScale = 0.94f)) togetherWith fadeOut(tween(150)) }) { s ->
        when (s) {
            Step.Welcome, Step.Error -> Shell {
                Hero(Icons.Filled.DeleteOutline, spin = false)
                Text("Yukkuri Studio をアンインストール", style = MaterialTheme.typography.headlineMedium, fontWeight = FontWeight.Bold)
                Text(dir.path, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.widthIn(max = 420.dp)) {
                    Text("プロジェクトと設定を残す", Modifier.weight(1f))
                    Switch(keepData, { keepData = it })
                }
                Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    OutlinedButton(onClick = onExit, shapes = ButtonDefaults.shapes(), modifier = Modifier.heightIn(min = 56.dp)) { Text("キャンセル") }
                    Button(
                        onClick = {
                            step = Step.Working
                            scope.launch {
                                withContext(Dispatchers.IO) { Installer.uninstall(dir, keepData) }
                                step = Step.Done
                            }
                        },
                        shapes = ButtonDefaults.shapes(),
                        colors = ButtonDefaults.buttonColors(containerColor = MaterialTheme.colorScheme.error, contentColor = MaterialTheme.colorScheme.onError),
                        modifier = Modifier.heightIn(min = 56.dp),
                    ) { Text("アンインストール") }
                }
            }
            Step.Working -> Shell {
                LoadingIndicator(Modifier.size(96.dp))
                Text("削除しています", style = MaterialTheme.typography.headlineMedium)
            }
            Step.Done -> Shell {
                Hero(Icons.Filled.Check, spin = true)
                Text("アンインストールしました", style = MaterialTheme.typography.headlineMedium, fontWeight = FontWeight.Bold)
                Button(onClick = onExit, shapes = ButtonDefaults.shapes(), modifier = Modifier.heightIn(min = 56.dp)) { Text("閉じる") }
            }
        }
    }
}

/** Entry for `--setup <dir>` / `--uninstall` (optionally `--silent`). Returns false when not in installer mode. */
fun runInstallerMode(args: Array<String>): Boolean {
    val silent = "--silent" in args
    val setupIdx = args.indexOf("--setup")
    val src = if (setupIdx >= 0) args.getOrNull(setupIdx + 1)?.let(::File) else null
    val uninstall = "--uninstall" in args
    if (src == null && !uninstall) return false
    val appDir = Installer.runningAppDir() ?: File(".").absoluteFile
    if (silent) {
        Installer.log("silent ${if (src != null) "install from $src" else "uninstall"}")
        val r = runCatching {
            if (src != null) {
                Installer.closeApps(Installer.defaultDir())
                val legacy = Installer.legacyMsiCodes()
                Installer.log("legacy: $legacy")
                Installer.removeLegacy(legacy)
                Installer.install(src, Installer.defaultDir(), desktop = true, startMenu = true) { _, _ -> }
            } else Installer.uninstall(appDir, keepData = true)
        }
        Installer.log("silent done: ${r.exceptionOrNull() ?: "ok"}")
        kotlin.system.exitProcess(if (r.isSuccess) 0 else 1)
    }
    application {
        Window(
            onCloseRequest = ::exitApplication,
            title = if (uninstall) "Yukkuri Studio アンインストール" else "Yukkuri Studio セットアップ",
            state = rememberWindowState(size = DpSize(720.dp, 640.dp), position = WindowPosition(Alignment.Center)),
            resizable = false,
            icon = DesktopPlatform.appIcon(),
        ) {
            YukkuriTheme("system") {
                if (uninstall) UninstallScreen(appDir, ::exitApplication) else SetupScreen(src!!, ::exitApplication)
            }
        }
    }
    return true
}
