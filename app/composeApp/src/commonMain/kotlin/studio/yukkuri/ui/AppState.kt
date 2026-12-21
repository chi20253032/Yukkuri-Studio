package studio.yukkuri.ui

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.ImageBitmap
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.doubleOrNull
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import studio.yukkuri.data.*

enum class Screen { Home, Editor }

/** All UI state. Business logic lives in Rust; this class only orchestrates calls. */
class AppState(val platform: PlatformApi, private val scope: CoroutineScope) {
    val core = Core(platform.core)

    var screen by mutableStateOf(Screen.Home)
    var project by mutableStateOf<Project?>(null)
    var projectPath by mutableStateOf<String?>(null)
    var dirty by mutableStateOf(false)
    var canUndo by mutableStateOf(false)
    var canRedo by mutableStateOf(false)
    var config by mutableStateOf(AppConfig())
    var info by mutableStateOf<JsonObject?>(null)
    var bouyomiConnected by mutableStateOf<Boolean?>(null)

    var selected by mutableStateOf<String?>(null)
    /** Multi-selection (always contains [selected] when that is set). */
    var selection by mutableStateOf<Set<String>>(emptySet())
    var clipboard by mutableStateOf<List<Item>>(emptyList())
    var snapEnabled by mutableStateOf(true)
    var altHeld by mutableStateOf(false)
    var ctrlHeld by mutableStateOf(false)
    var shiftHeld by mutableStateOf(false)
    var tlZoom by mutableStateOf(60f)
    var boxes by mutableStateOf<List<ItemBox>>(emptyList())
    var exportJobs by mutableStateOf<List<ExportJob>>(emptyList())
    var autosaves by mutableStateOf<List<AutosaveEntry>>(emptyList())
    var update by mutableStateOf<UpdateInfo?>(null)
    var updateProgress by mutableStateOf<Float?>(null)
    var showLibrary by mutableStateOf(false)
    var showThumbnail by mutableStateOf(false)
    var showQueue by mutableStateOf(false)
    var showAiGenerate by mutableStateOf(false)
    var showAiRewrite by mutableStateOf(false)
    var showYoutube by mutableStateOf(false)
    var showTemplates by mutableStateOf(false)
    var showShortcuts by mutableStateOf(false)
    internal var queueJob: Job? = null
    internal var boxJob: Job? = null
    var focusEditor: () -> Unit = {}

    // v3
    var undoLabel by mutableStateOf<String?>(null)
    var redoLabel by mutableStateOf<String?>(null)
    var showExport by mutableStateOf(false)
    var showScript by mutableStateOf(false)
    var showReplace by mutableStateOf(false)
    var showPalette by mutableStateOf(false)
    var showHistory by mutableStateOf(false)
    var showScriptView by mutableStateOf(false)
    var showImport by mutableStateOf(false)
    var showSounds by mutableStateOf(false)
    var showMic by mutableStateOf(false)
    var showBundle by mutableStateOf(false)
    var showSaveTemplate by mutableStateOf(false)
    /** Marker being edited (empty id = new). */
    var editMarker by mutableStateOf<Marker?>(null)
    /** Title and results of a check. */
    var showFindings by mutableStateOf<Pair<String, List<Finding>>?>(null)
    /** Video clip whose silence is being cut. */
    var silenceFor by mutableStateOf<String?>(null)
    /** AI request waiting for an optional wish: "direct" | "opening" | "ending". */
    var aiAsk by mutableStateOf<String?>(null)
    var aiProgress by mutableStateOf<AiProgress?>(null)
    var aiHunks by mutableStateOf<List<Hunk>>(emptyList())
    /** The big list of AI changes. */
    var showChanges by mutableStateOf(false)
    var aiAccepted by mutableStateOf<Set<Int>>(emptySet())
    var aiVariants by mutableStateOf<Pair<String, List<AiVariant>>?>(null)
    var projectTemplates by mutableStateOf<List<ProjectTemplate>>(emptyList())
    /** (wanted, current) version after an update that did not arrive. */
    var updateFailed by mutableStateOf<Pair<String, String>?>(null)
    /** 0 = no guide, 1.. = step shown in the editor. */
    var guideStep by mutableStateOf(0)
    val waveforms = mutableStateMapOf<String, List<Float>>()
    /** Preview size while playing (1 = full); lowered when the computer can't keep up. */
    var playScale by mutableStateOf(1f)
    var time by mutableStateOf(0.0)
    var playing by mutableStateOf(false)
    var preview by mutableStateOf<ImageBitmap?>(null)
    var busy by mutableStateOf<String?>(null)
    val messages = mutableStateListOf<String>()

    // input bar
    var inputCharacter by mutableStateOf("reimu")
    var inputExpression by mutableStateOf(Expression.Normal)

    // AI co-creation
    var aiOpen by mutableStateOf(false)
    val aiChat = mutableStateListOf<ChatMessage>()
    var aiPendingScript by mutableStateOf<String?>(null)
    var aiThinking by mutableStateOf(false)

    var exportStatus by mutableStateOf<ExportStatus?>(null)

    // files that could not be found when the project was opened
    var missingFiles by mutableStateOf<List<String>>(emptyList())

    // AI options
    var aiPartial by mutableStateOf(false)
    var aiStaged by mutableStateOf(false)
    var aiPolish by mutableStateOf(false)
    var aiPendingDiff by mutableStateOf<List<List<String>>>(emptyList())

    // recorder
    var showRecorder by mutableStateOf(false)
    var showProjectSettings by mutableStateOf(false)
    var showSettings by mutableStateOf(false)
    var settingsTab by mutableStateOf(0)
    var recordOptions by mutableStateOf(RecordOptions())
    var recordStatus by mutableStateOf(RecordStatus())
    private var recordJob: Job? = null

    val gpu: GpuInfo?
        get() = info?.get("gpu")?.let { runCatching { YkJson.decodeFromJsonElement(GpuInfo.serializer(), it) }.getOrNull() }

    private var renderJob: Job? = null
    private var playJob: Job? = null

    init {
        platform.core.init(platform.dataDir())
        scope.launch {
            runCatching { info = core.call("version") }
            loadConfig()
            if (platform.isDesktop && config.engines.bouyomiAutostart && config.engines.bouyomiDir.isNotBlank()) {
                runCatching { core.call("bouyomi_autostart") }
            }
            checkBouyomi()
            loadAutosaves()
            loadProjectTemplates()
            checkUpdateResult()
            checkUpdate(silent = true)
        }
        scope.launch {
            while (isActive) {
                delay(((config.autosaveSeconds.coerceAtLeast(15)) * 1000).toLong())
                if (project != null && dirty) runCatching { core.call("autosave") }
            }
        }
    }

    fun toast(msg: String) {
        messages.add(msg)
    }

    private suspend fun guarded(label: String?, block: suspend () -> Unit) {
        busy = label
        try {
            block()
        } catch (e: CoreException) {
            toast(e.message ?: "エラー")
        } catch (e: Exception) {
            toast("エラー: ${e.message}")
        } finally {
            busy = null
        }
    }

    fun scopeLaunch(block: suspend CoroutineScope.() -> Unit): Job = scope.launch(block = block)

    fun launch(label: String? = null, block: suspend () -> Unit) {
        scope.launch { guarded(label, block) }
    }

    suspend fun loadConfig() {
        val c = core.call("get_config")
        config = YkJson.decodeFromJsonElement(AppConfig.serializer(), c)
    }

    fun saveConfig(c: AppConfig) = launch {
        core.call("set_config", mapOf("config" to enc(c)))
        config = c
        checkBouyomi()
    }

    private var warnedOutdated = false

    suspend fun checkBouyomi() {
        val r = runCatching { core.call("bouyomi_status") }.getOrNull()
        bouyomiConnected = r?.get("connected")?.jsonPrimitive?.booleanOrNull
        if (r?.get("outdated")?.jsonPrimitive?.booleanOrNull == true && !warnedOutdated) {
            warnedOutdated = true
            toast("棒読みちゃんのプラグインが古いバージョンです（v${r["plugin_version"]?.jsonPrimitive?.content}）。設定 → 音声 →「棒読みちゃんにプラグインを導入」で更新してください。")
        }
    }

    suspend fun refreshRecent() {
        val r = core.call("recent")
        config = config.copy(recent = YkJson.decodeFromJsonElement(kotlinx.serialization.builtins.ListSerializer(RecentEntry.serializer()), r["recent"]!!))
    }

    /** Apply a full engine state response. */
    fun applyState(s: JsonObject) {
        s["project"]?.let { project = YkJson.decodeFromJsonElement(Project.serializer(), it) }
        projectPath = s["path"]?.jsonPrimitive?.let { if (it.isString) it.content else null }
        dirty = s["dirty"]?.jsonPrimitive?.booleanOrNull ?: dirty
        canUndo = s["can_undo"]?.jsonPrimitive?.booleanOrNull ?: canUndo
        undoLabel = s["undo_label"]?.jsonPrimitive?.let { if (it.isString) it.content else null }
        redoLabel = s["redo_label"]?.jsonPrimitive?.let { if (it.isString) it.content else null }
        canRedo = s["can_redo"]?.jsonPrimitive?.booleanOrNull ?: canRedo
        s["warnings"]?.jsonArray?.forEach { w -> toast(w.jsonPrimitive.content) }
        project?.let { p ->
            if (p.characters.none { it.id == inputCharacter }) inputCharacter = p.characters.firstOrNull()?.id ?: ""
            if (selected != null && p.items.none { it.id == selected }) selected = null
            val ids = p.items.mapTo(HashSet()) { it.id }
            if (selection.any { it !in ids }) selection = selection.filterTo(HashSet()) { it in ids }
        }
        requestFrame()
    }

    suspend fun cmd(name: String, args: Map<String, kotlinx.serialization.json.JsonElement> = emptyMap()) {
        applyState(core.call(name, args))
    }

    fun run(name: String, args: Map<String, kotlinx.serialization.json.JsonElement> = emptyMap(), label: String? = null) = launch(label) { cmd(name, args) }

    // ---------- navigation ----------
    fun newProject(template: String, name: String = "") = launch("作成中…") {
        cmd("new_project", mapOf("template" to str(template), "name" to str(name)))
        time = 0.0
        aiChat.clear()
        clearPending()
        waveforms.clear()
        screen = Screen.Editor
    }

    fun openProject(path: String) = launch("読み込み中…") {
        cmd(if (path.lowercase().endsWith(".ykpack")) "package_open" else "open", mapOf("path" to str(path)))
        time = 0.0
        aiChat.clear()
        clearPending()
        waveforms.clear()
        project?.aiHistory?.let { aiChat.addAll(it) }
        screen = Screen.Editor
        checkMissing()
        cmd("synth_all")
    }

    suspend fun checkMissing() {
        val r = runCatching { core.call("missing_files") }.getOrNull() ?: return
        missingFiles = r["missing"]?.jsonArray?.map { it.jsonPrimitive.content } ?: emptyList()
    }

    fun autoRelink(dir: String? = null) = launch("ファイルを探しています…") {
        val r = core.call("auto_relink", mapOf("dir" to str(dir)))
        applyState(r)
        missingFiles = r["missing"]?.jsonArray?.map { it.jsonPrimitive.content } ?: emptyList()
        toast("${r["fixed"]?.jsonPrimitive?.content ?: 0} 件のファイルを見つけました")
    }

    fun relink(from: String, to: String) = launch {
        applyState(core.call("relink", mapOf("from" to str(from), "to" to str(to))))
        checkMissing()
    }

    fun goHome() = launch {
        stop()
        refreshRecent()
        screen = Screen.Home
    }

    fun save(saveAs: Boolean = false) = launch("保存中…") {
        var path = projectPath
        if (path == null || saveAs) {
            path = platform.pickSave("プロジェクトを保存", (project?.name ?: "project") + ".ykproj", "ykproj") ?: return@launch
            if (!path.endsWith(".ykproj")) path += ".ykproj"
        }
        cmd("save", mapOf("path" to str(path)))
        toast("保存しました")
    }

    // ---------- editing ----------
    fun addLine(text: String) = launch("音声合成中…") {
        val after = selected?.takeIf { id -> project?.items?.firstOrNull { it.id == id }?.kind is ItemKind.Line }
        val r = core.call(
            "add_line",
            mapOf("character" to str(inputCharacter), "text" to str(text), "expression" to str(inputExpression.key), "after" to str(after)),
        )
        applyState(r)
        r["added"]?.jsonPrimitive?.content?.let { id ->
            selected = id
            project?.items?.firstOrNull { it.id == id }?.let { time = it.start + 0.05 }
        }
        requestFrame()
    }

    fun previewVoice(text: String) = launch {
        core.call("preview_voice", mapOf("character" to str(inputCharacter), "text" to str(text)))
    }

    fun previewCharacterVoice(c: Character) = launch("試聴中…") {
        core.call("preview_voice", mapOf("character_def" to enc(c), "text" to str("こんにちは、${c.name}です。ゆっくりしていってね！")))
    }

    fun updateItem(item: Item, synth: Boolean = false) = run("update_item", mapOf("item" to enc(item), "synth" to bool(synth)))
    fun addItem(item: Item) = run("add_item", mapOf("item" to enc(item)))
    fun deleteSelected() {
        val ids = selectedIds()
        if (ids.isEmpty()) return
        run("delete_items", mapOf("ids" to enc(ids)))
    }
    fun moveItem(id: String, start: Double, layer: Int? = null) =
        run("move_item", mapOf("id" to str(id), "start" to num(start), "layer" to num(layer)))
    fun undo() = run("undo")
    fun redo() = run("redo")
    fun updateCharacter(c: Character) = run("update_character", mapOf("character" to enc(c)), "音声を更新中…")
    fun updateSettings(s: VideoSettings, name: String) = run("update_settings", mapOf("settings" to enc(s), "name" to str(name)))
    fun replaceText(from: String, to: String) = launch {
        val r = core.call("replace_text", mapOf("from" to str(from), "to" to str(to)))
        applyState(r)
        toast("${r["replaced"]?.jsonPrimitive?.content ?: 0} 件置換しました")
    }

    fun newItemAt(kind: ItemKind, layer: Int, duration: Double = 3.0): Item =
        Item(id = "", layer = layer, start = time, duration = duration, animIn = Anim.Fade, animOut = Anim.Fade, kind = kind)

    // ---------- preview ----------
    /** Preview renders at the export resolution (same renderer, same quality as the output). */
    fun requestFrame(w: Int = previewWidth()) {
        val p = project ?: return
        val h = (w.toLong() * p.settings.height / p.settings.width.coerceAtLeast(1)).toInt().coerceAtLeast(2)
        renderJob?.cancel()
        renderJob = scope.launch {
            val t = time
            val img = withContext(Dispatchers.Default) { core.render(t, w, h)?.let { platform.rgbaToImage(it, w, h) } }
            if (img != null) preview = img
            refreshBoxes()
        }
    }

    fun previewWidth(): Int {
        val full = (project?.settings?.width ?: 1920).coerceIn(320, 3840)
        if (!playing) return full
        // full quality when paused, lighter while playing when it can't keep up (phones: at most HD)
        val most = if (platform.isDesktop) full else full.coerceAtMost(1280)
        return if (config.autoQuality) ((most * playScale).toInt() / 2 * 2).coerceAtLeast(320) else most
    }

    fun seek(t: Double) {
        time = t.coerceIn(0.0, (project?.duration ?: 0.0) + 1.0)
        if (playing) play() else requestFrame()
    }

    fun play() {
        playJob?.cancel()
        playJob = scope.launch {
            try {
                core.call("play", mapOf("from" to num(time)))
            } catch (e: CoreException) {
                // no audio device: play silently with a wall clock
                toast(e.message ?: "")
            }
            playing = true
            val startWall = platform.now()
            val startT = time
            val end = project?.duration ?: 0.0
            var slow = 0
            var fast = 0
            while (isActive && playing) {
                val began = platform.now()
                val pos = runCatching { core.call("playback") }.getOrNull()
                val audioPlaying = pos?.get("playing")?.jsonPrimitive?.booleanOrNull == true
                time = if (audioPlaying) pos!!["t"]!!.jsonPrimitive.doubleOrNull ?: time else startT + (platform.now() - startWall) / 1000.0
                val w = previewWidth()
                val p = project ?: break
                val h = (w.toLong() * p.settings.height / p.settings.width).toInt()
                val t = time
                val img = withContext(Dispatchers.Default) { core.render(t, w, h)?.let { platform.rgbaToImage(it, w, h) } }
                if (img != null) preview = img
                if (time >= end + 0.3) break
                // several slow frames in a row: smaller picture; clearly fast again: larger
                val took = platform.now() - began
                if (took > 45) { slow++; fast = 0 } else { slow = 0; if (took < 12) fast++ else fast = 0 }
                if (slow >= 6 && playScale > 0.3f) { playScale = (playScale * 0.75f).coerceAtLeast(0.3f); slow = 0 }
                if (fast >= 120 && playScale < 1f) { playScale = (playScale / 0.75f).coerceAtMost(1f); fast = 0 }
                delay(16)
            }
            playing = false
            runCatching { core.call("stop") }
            requestFrame()
        }
    }

    fun stop() {
        playing = false
        playJob?.cancel()
        scope.launch { runCatching { core.call("stop") } }
        requestFrame()
    }

    fun togglePlay() = if (playing) stop() else play()

    // ---------- export ----------
    fun startExport(opt: ExportOptions) = launch {
        core.call("export_start", mapOf("options" to enc(opt)))
        exportStatus = ExportStatus(running = true)
        while (true) {
            delay(250)
            val s = YkJson.decodeFromJsonElement(ExportStatus.serializer(), core.call("export_status"))
            exportStatus = s
            if (!s.running) break
        }
    }

    fun cancelExport() = launch { core.call("export_cancel") }

    // ---------- AI ----------
    fun sendAi(message: String) {
        if (message.isBlank() || aiThinking) return
        val history = aiChat.toList()
        aiChat.add(ChatMessage("user", message))
        aiThinking = true
        watchAi()
        scope.launch {
            try {
                // partial edit: the selected timeline item → its line in the script
                val lines = if (aiPartial && selected != null) {
                    val m = core.call("script_get")["lines"]?.jsonObject
                    listOfNotNull(m?.get(selected!!)?.jsonPrimitive?.content?.toIntOrNull())
                } else emptyList()
                if (aiPartial && lines.isEmpty()) toast("部分修正：タイムラインで直したいセリフを選んでください（今回は全体を対象にします）")
                val opt = AiOptions(onlyLines = lines, staged = aiStaged, polish = aiPolish)
                val r = core.call("ai_chat", mapOf("history" to enc(history), "message" to str(message), "options" to enc(opt)))
                val res = YkJson.decodeFromJsonElement(AiResult.serializer(), r)
                val text = buildString {
                    res.outline?.let { append("【構成案】\n$it\n\n") }
                    append(res.explanation.ifBlank { if (res.script != null) "台本を作成しました。" else "" })
                    if (res.attempts > 1) append("\n（検証エラーを自動修正しました: ${res.attempts - 1} 回）")
                    if (lines.isNotEmpty()) append("\n（${lines.joinToString()} 行目だけを修正）")
                }
                aiChat.add(ChatMessage("assistant", text))
                setPending(res)
            } catch (e: Exception) {
                aiChat.add(ChatMessage("assistant", "⚠ ${e.message}"))
            } finally {
                aiThinking = false
            }
        }
    }

    // ---------- recorder ----------
    fun startRecording() = launch {
        val r = core.call("rec_start", mapOf("options" to enc(recordOptions)))
        recordStatus = YkJson.decodeFromJsonElement(RecordStatus.serializer(), r)
        pollRecorder()
    }

    fun pollRecorder() {
        recordJob?.cancel()
        recordJob = scope.launch {
            while (isActive) {
                val st = runCatching { YkJson.decodeFromJsonElement(RecordStatus.serializer(), core.call("rec_status")) }.getOrNull() ?: break
                val wasRecording = recordStatus.recording
                recordStatus = st
                if (wasRecording && !st.recording) {
                    st.lastFile?.let { toast("録画を保存しました: $it") }
                    st.error?.let { toast("録画エラー: $it") }
                }
                delay(500)
            }
        }
    }

    fun stopRecording() = launch("録画を保存中…") {
        val r = core.call("rec_stop")
        r["file"]?.jsonPrimitive?.let { if (it.isString) toast("録画を保存しました: ${it.content}") }
        recordStatus = YkJson.decodeFromJsonElement(RecordStatus.serializer(), core.call("rec_status"))
    }

    fun saveReplay() = launch("リプレイを保存中…") {
        val r = core.call("rec_replay")
        toast("リプレイを保存しました: ${r["file"]?.jsonPrimitive?.content}")
        recordStatus = YkJson.decodeFromJsonElement(RecordStatus.serializer(), core.call("rec_status"))
    }

    fun addVideoToTimeline(path: String) = run("add_video", mapOf("path" to str(path), "start" to num(time)), "動画を追加中…")
}
