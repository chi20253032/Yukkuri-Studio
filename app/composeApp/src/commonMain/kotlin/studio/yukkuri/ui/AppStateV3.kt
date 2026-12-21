package studio.yukkuri.ui

import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.serialization.builtins.ListSerializer
import kotlinx.serialization.builtins.serializer
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.doubleOrNull
import kotlinx.serialization.json.intOrNull
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonPrimitive
import studio.yukkuri.data.*

/* v3.0: history, markers, tracks, groups, script tools, sounds, AI director, bundle export, guide. */

private fun JsonObject.text(k: String): String? = (this[k]?.jsonPrimitive)?.let { if (it.isString) it.content else null }

// ---------- history ----------
class History(val labels: List<String>, val current: Int)

fun AppState.loadHistory(onResult: (History) -> Unit) = launch {
    val r = core.call("history")
    onResult(History(YkJson.decodeFromJsonElement(ListSerializer(String.serializer()), r["history"]!!), r["current"]?.jsonPrimitive?.intOrNull ?: 0))
}

fun AppState.jumpHistory(index: Int) = run("history_jump", mapOf("index" to num(index)))

// ---------- markers / tracks / groups ----------
fun AppState.setMarker(m: Marker) = run("marker_set", mapOf("id" to str(m.id), "t" to num(m.t), "text" to str(m.text), "color" to enc(m.color)))
fun AppState.addMarker() {
    if (project == null) return
    editMarker = Marker("", time)
}
fun AppState.deleteMarker(id: String) = run("marker_delete", mapOf("id" to str(id)))
fun AppState.setTrack(t: Track) = run("track_set", mapOf("track" to enc(t)))

fun AppState.groupSelection() = run("group_items", mapOf("ids" to enc(selectedIds())))
fun AppState.ungroupSelection() = run("ungroup_items", mapOf("ids" to enc(selectedIds())))
fun AppState.colorSelection(c: Rgba?) {
    val args = mutableMapOf("ids" to enc(selectedIds()))
    if (c != null) args["color"] = enc(c)
    run("color_items", args)
}

/** Delete, or delete and close the gap when "詰める" is on. */
fun AppState.deleteByMode() = if (config.ripple) rippleDelete() else deleteSelected()

fun AppState.toggleRipple() {
    saveConfigQuiet(config.copy(ripple = !config.ripple))
    toast(if (config.ripple) "削除したら後ろを詰めます" else "削除しても後ろは動きません")
}

/** Save the configuration without re-checking the voice engine. */
fun AppState.saveConfigQuiet(c: AppConfig) {
    config = c
    launch { core.call("set_config", mapOf("config" to enc(c))) }
}

// ---------- script ----------
fun AppState.moveLine(id: String, before: String?) = run("move_line", mapOf("id" to str(id), "before" to str(before)))

private fun findings(r: JsonObject) = YkJson.decodeFromJsonElement(ListSerializer(Finding.serializer()), r["findings"]!!)

fun AppState.runLint() = launch("台本を確認中…") {
    showFindings = "台本チェック" to findings(core.call("lint"))
}

fun AppState.preflight(onResult: (List<Finding>) -> Unit) = launch { onResult(findings(core.call("preflight"))) }

/** Jump to the place a finding is about. */
fun AppState.goTo(f: Finding) {
    if (f.id != null && project?.items?.any { it.id == f.id } == true) select(f.id)
    seek(f.t + 0.01)
}

fun AppState.importPreview(path: String?, text: String?, onResult: (List<ImportedLine>) -> Unit) = launch {
    val r = core.call("import_preview", mapOf("path" to str(path), "text" to str(text)))
    onResult(YkJson.decodeFromJsonElement(ListSerializer(ImportedLine.serializer()), r["lines"]!!))
}

fun AppState.importApply(path: String?, text: String?, replace: Boolean) = launch("取り込み中…") {
    val r = core.call("import_apply", mapOf("path" to str(path), "text" to str(text), "replace" to bool(replace)))
    applyState(r)
    toast("${r["added"]?.jsonArray?.size ?: 0} 個のセリフを取り込みました")
}

// ---------- voice / sound ----------
fun AppState.accent(text: String, onResult: (List<Mora>) -> Unit) = launch {
    onResult(YkJson.decodeFromJsonElement(ListSerializer(Mora.serializer()), core.call("accent", mapOf("text" to str(text)))["moras"]!!))
}

/** Speak lines (character, text) without adding them to the project. */
fun AppState.listen(lines: List<List<String>>) = launch("音声合成中…") { core.call("listen", mapOf("lines" to enc(lines))) }

fun AppState.listenLine(l: ItemKind.Line, tune: List<MoraTune>) = launch("音声合成中…") {
    // the reading carries the accent, the character's own voice speaks it
    core.call("listen", mapOf("lines" to enc(listOf(listOf(l.character, l.reading ?: l.text))), "tune" to enc(tune)))
}

fun AppState.stopSound() = launch { core.call("stop") }

fun AppState.builtinSounds(onResult: (se: List<BuiltinSound>, bgm: List<BuiltinSound>) -> Unit) = launch {
    val r = core.call("builtin_sounds")
    val s = ListSerializer(BuiltinSound.serializer())
    onResult(YkJson.decodeFromJsonElement(s, r["se"]!!), YkJson.decodeFromJsonElement(s, r["bgm"]!!))
}

fun AppState.previewSound(path: String) = launch { core.call("preview_sound", mapOf("path" to str(path))) }

fun AppState.addSound(path: String, bgm: Boolean) = addItem(
    if (bgm) newItemAt(ItemKind.Bgm(path), Layers.BGM, (project?.duration ?: 10.0).coerceAtLeast(5.0)).copy(start = 0.0)
    else newItemAt(ItemKind.Se(path), Layers.SE, 1.0)
)

private val waveLock = Mutex()

/** Everything that changes how the sound of an item looks. */
fun waveKey(it: Item): String = when (val k = it.kind) {
    is ItemKind.Line -> "L|${k.hashCode()}|${it.duration}|${it.extra.tune.hashCode()}"
    is ItemKind.Bgm -> "B|${k.path}|${it.duration}|${it.extra.trim}"
    is ItemKind.Se -> "S|${k.path}|${it.duration}|${it.extra.trim}"
    is ItemKind.Video -> "V|${k.path}|${it.duration}|${k.trim}|${k.speed}"
    else -> ""
}

/** Loads the waveform once per sound; lines without a voice yet are asked again later. */
suspend fun AppState.loadWaveform(item: Item) {
    val key = waveKey(item)
    if (key.isEmpty() || key in waveforms) return
    waveLock.withLock {
        if (key in waveforms) return
        val n = (item.duration * 12).toInt().coerceIn(24, 1600)
        val r = runCatching { core.call("waveform", mapOf("id" to str(item.id), "n" to num(n))) }
        val peaks = r.getOrNull()?.get("peaks")?.let { YkJson.decodeFromJsonElement(ListSerializer(Float.serializer()), it) }
        if (waveforms.size > 600) waveforms.clear()
        if (peaks != null) waveforms[key] = peaks
        else if (item.kind !is ItemKind.Line) waveforms[key] = emptyList()
    }
}

class Silence(val ranges: List<List<Double>>, val total: Double)

fun AppState.findSilence(id: String, db: Float, min: Float, onResult: (Silence) -> Unit) = launch("無音を探しています…") {
    val r = core.call("silence_find", mapOf("id" to str(id), "db" to num(db), "min" to num(min)))
    onResult(Silence(YkJson.decodeFromJsonElement(ListSerializer(ListSerializer(Double.serializer())), r["ranges"]!!), r["total"]?.jsonPrimitive?.doubleOrNull ?: 0.0))
}

fun AppState.cutSilence(id: String, s: Silence, ripple: Boolean) = launch("カット中…") {
    val r = core.call("silence_cut", mapOf("id" to str(id), "ranges" to enc(s.ranges), "ripple" to bool(ripple)))
    applyState(r)
    toast("無音 ${s.ranges.size} か所（${formatTime(r["removed"]?.jsonPrimitive?.doubleOrNull ?: 0.0)}）をカットしました")
}

// ---------- microphone ----------
class MicStatus(val available: Boolean, val recording: Boolean, val seconds: Double, val level: Float)

suspend fun AppState.micStatus(): MicStatus {
    val r = core.call("mic_status")
    return MicStatus(
        r["available"]?.jsonPrimitive?.booleanOrNull == true, r["recording"]?.jsonPrimitive?.booleanOrNull == true,
        r["seconds"]?.jsonPrimitive?.doubleOrNull ?: 0.0, (r["level"]?.jsonPrimitive?.doubleOrNull ?: 0.0).toFloat(),
    )
}

fun AppState.micStart() = launch { core.call("mic_start") }
fun AppState.micStop(at: Double, discard: Boolean) = launch(if (discard) null else "録音を追加中…") {
    val r = core.call("mic_stop", mapOf("at" to num(at), "discard" to bool(discard)))
    applyState(r)
    r.text("added")?.let { select(it); toast("録音をタイムラインに追加しました") }
}

// ---------- templates / package ----------
fun AppState.loadProjectTemplates() = launch {
    projectTemplates = YkJson.decodeFromJsonElement(ListSerializer(ProjectTemplate.serializer()), core.call("project_templates")["templates"]!!)
}

fun AppState.saveProjectTemplate(name: String, content: Boolean) = launch {
    core.call("project_template_save", mapOf("name" to str(name), "content" to bool(content)))
    toast("テンプレート「$name」を保存しました。ホーム画面から使えます")
    loadProjectTemplates()
}

fun AppState.deleteProjectTemplate(id: String) = launch {
    core.call("project_template_delete", mapOf("id" to str(id)))
    loadProjectTemplates()
}

fun AppState.savePackage() = launch("素材をまとめています…") {
    val path = platform.pickSave("素材ごと1つのファイルに保存", (project?.name ?: "project") + ".ykpack", "ykpack") ?: return@launch
    val r = core.call("package_save", mapOf("path" to str(path)))
    val missing = r["missing"]?.jsonArray?.size ?: 0
    toast("素材 ${r["files"]?.jsonPrimitive?.content} 個ごと保存しました" + if (missing > 0) "（見つからない素材が $missing 個あります）" else "")
    if (!platform.isDesktop) platform.reveal(path)
}

// ---------- bundle export ----------
fun AppState.exportBundle(dir: String, parts: List<String>, opt: ExportOptions) = launch("書き出しの準備中…") {
    val r = core.call("export_bundle", mapOf("dir" to str(dir), "parts" to enc(parts), "options" to enc(opt)))
    val made = r["files"]?.jsonArray?.size ?: 0
    val queued = r["queued"]?.jsonArray?.size ?: 0
    toast("$made 個のファイルを作成しました" + if (queued > 0) "。動画・音声 $queued 本は書き出しキューで処理します" else "")
    if (queued > 0) {
        pollQueue()
        showQueue = true
    }
}

// ---------- updates ----------
suspend fun AppState.checkUpdateResult() {
    val r = runCatching { core.call("update_result", mapOf("current" to str(appVersion()))) }.getOrNull() ?: return
    when (r.text("status")) {
        "done" -> toast("v${r.text("current")} に更新しました")
        "failed" -> updateFailed = (r.text("wanted") ?: "") to (r.text("current") ?: "")
    }
}

// ---------- AI ----------
/** Remember an AI result as cards that are accepted one by one. */
fun AppState.setPending(res: AiResult) {
    aiPendingScript = res.script
    aiPendingDiff = res.diff
    aiHunks = res.hunks
    aiAccepted = res.hunks.indices.toSet()
    showChanges = res.hunks.isNotEmpty()
}

fun AppState.clearPending() {
    aiPendingScript = null
    aiPendingDiff = emptyList()
    aiHunks = emptyList()
    aiAccepted = emptySet()
    showChanges = false
}

/** Apply the accepted cards. */
fun AppState.applyPending() {
    val full = aiPendingScript ?: return
    launch("AIの変更を適用中…") {
        val script = if (aiHunks.isEmpty() || aiAccepted.size == aiHunks.size) full else {
            val r = core.call("script_merge", mapOf("diff" to enc(aiPendingDiff), "accepted" to enc(aiAccepted.sorted())))
            if (r["valid"]?.jsonPrimitive?.booleanOrNull != true) {
                val e = (r["errors"] as? JsonArray)?.firstOrNull()?.jsonPrimitive?.content ?: ""
                toast("選んだ変更だけでは台本が成り立ちません。関係する変更も選んでください（$e）")
                return@launch
            }
            r.text("script")!!
        }
        cmd("script_apply", mapOf("script" to str(script), "label" to str("AIの変更を適用")))
        clearPending()
        time = 0.0
        toast("AIの変更を適用しました（元に戻す: Ctrl+Z）")
    }
}

fun AppState.cancelAi() = launch { core.call("ai_cancel") }

/** Follow a running AI job until [aiThinking] ends. */
fun AppState.watchAi() {
    scopeLaunch {
        while (isActive && aiThinking) {
            delay(400)
            aiProgress = runCatching { YkJson.decodeFromJsonElement(AiProgress.serializer(), core.call("ai_progress")) }.getOrNull()
        }
        aiProgress = null
    }
}

private fun AppState.aiJob(user: String, block: suspend () -> Unit) {
    if (aiThinking) {
        toast("AI が作業中です。終わるのを待つか、中止してください")
        return
    }
    aiChat.add(ChatMessage("user", user))
    aiThinking = true
    aiOpen = true
    watchAi()
    scopeLaunch {
        try {
            block()
        } catch (e: Exception) {
            aiChat.add(ChatMessage("assistant", "⚠ ${e.message}"))
        } finally {
            aiThinking = false
        }
    }
}

/** Direction for the whole video; the dialogue stays word for word. */
fun AppState.aiDirect(wish: String) = aiJob("一本まるごと演出を付けて" + if (wish.isBlank()) "" else "（$wish）") {
    val res = YkJson.decodeFromJsonElement(AiResult.serializer(), core.call("ai_direct", mapOf("instruction" to str(wish))))
    aiChat.add(ChatMessage("assistant", res.explanation.ifBlank { "演出を付けました。" } + "\nセリフは変えていません。下のカードで1つずつ選べます。"))
    setPending(res)
}

fun AppState.aiVariants(ending: Boolean, wish: String) = aiJob((if (ending) "オチ" else "冒頭") + "の案を3つ出して" + if (wish.isBlank()) "" else "（$wish）") {
    val r = core.call("ai_variants", mapOf("part" to str(if (ending) "ending" else "opening"), "instruction" to str(wish)))
    val v = YkJson.decodeFromJsonElement(ListSerializer(AiVariant.serializer()), r["variants"]!!)
    aiChat.add(ChatMessage("assistant", v.mapIndexed { i, x -> "案${i + 1}「${x.title}」 ${x.reason}" }.joinToString("\n")))
    aiVariants = (if (ending) "オチ" else "冒頭") to v
}

fun AppState.applyVariant(v: AiVariant) = launch("適用中…") {
    cmd("script_apply", mapOf("script" to str(v.script), "label" to str("AIの案「${v.title}」を適用")))
    aiVariants = null
    toast("「${v.title}」を適用しました（元に戻す: Ctrl+Z）")
}

fun AppState.aiReview() = aiJob("この動画をレビューして") {
    val f = findings(core.call("ai_review"))
    aiChat.add(ChatMessage("assistant", if (f.isEmpty()) "気になる点は見つかりませんでした。" else "${f.size} 件の気になる点を見つけました。"))
    if (f.isNotEmpty()) showFindings = "AIレビュー" to f
}

// ---------- first steps ----------
fun AppState.finishGuide() {
    guideStep = 0
    if (!config.guideDone) saveConfigQuiet(config.copy(guideDone = true))
}
