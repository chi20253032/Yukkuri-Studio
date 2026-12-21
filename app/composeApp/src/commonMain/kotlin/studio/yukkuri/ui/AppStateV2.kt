package studio.yukkuri.ui

import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.serialization.builtins.ListSerializer
import kotlinx.serialization.builtins.MapSerializer
import kotlinx.serialization.builtins.serializer
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.doubleOrNull
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.longOrNull
import studio.yukkuri.data.*

/* v2.0 editing features: multi-select, clipboard, snapping, ripple, keyframes, queue, recovery, update, AI 2.0. */

const val APP_VERSION_FALLBACK = "3.0.0"

fun AppState.selectedIds(): List<String> = (selection + listOfNotNull(selected)).toList()

fun AppState.select(id: String?, additive: Boolean = false) {
    if (id == null) {
        selected = null
        selection = emptySet()
        return
    }
    if (additive) {
        selection = if (id in selection) selection - id else selection + id + listOfNotNull(selected)
        selected = if (id in selection) id else selection.firstOrNull()
    } else {
        selected = id
        // grouped items are selected together
        selection = project?.withGroups(listOf(id))?.toSet()?.plus(id) ?: setOf(id)
    }
}

fun AppState.selectAll() {
    val p = project ?: return
    selection = p.items.map { it.id }.toSet()
    selected = p.items.firstOrNull()?.id
}

/** Snap [t] to the nearest snap point within [tolerance] seconds. Returns (time, snappedTo). */
fun AppState.snap(t: Double, exclude: Set<String>, tolerance: Double, includePlayhead: Boolean = true, excludeEnd: Boolean = false): Pair<Double, Double?> {
    val p = project ?: return t to null
    if (!snapEnabled) return t to null
    var pts = p.snapPoints(exclude)
    if (excludeEnd) pts = pts.filter { kotlin.math.abs(it - p.duration) > 1e-6 || it == 0.0 }
    if (includePlayhead) pts = pts + time
    val best = pts.minByOrNull { kotlin.math.abs(it - t) } ?: return t to null
    return if (kotlin.math.abs(best - t) <= tolerance) best to best else t to null
}

fun AppState.moveItems(ids: List<String>, delta: Double, layerDelta: Int = 0) {
    if (ids.isEmpty() || (delta == 0.0 && layerDelta == 0)) return
    run("move_items", mapOf("ids" to enc(ids), "delta" to num(delta), "layer_delta" to num(layerDelta)))
}

fun AppState.resizeItem(item: Item, start: Double, duration: Double) {
    val s = start.coerceAtLeast(0.0)
    val d = duration.coerceAtLeast(0.05)
    updateItem(item.copy(start = s, duration = d))
}

fun AppState.copySelection(cut: Boolean = false) {
    val p = project ?: return
    val ids = selectedIds().toSet()
    val items = p.items.filter { it.id in ids }
    if (items.isEmpty()) return
    clipboard = items
    toast(if (cut) "${items.size} 件を切り取りました" else "${items.size} 件をコピーしました")
    if (cut) run("delete_items", mapOf("ids" to enc(ids.toList())))
}

fun AppState.paste(at: Double = time) {
    if (clipboard.isEmpty()) return
    launch("貼り付け中…") {
        val r = core.call("paste_items", mapOf("items" to enc(clipboard), "at" to num(at), "synth" to bool(true)))
        applyState(r)
        val newIds = (r["added"] as? kotlinx.serialization.json.JsonArray)?.map { it.jsonPrimitive.content }.orEmpty()
        if (newIds.isNotEmpty()) {
            selection = newIds.toSet()
            selected = newIds.first()
        }
    }
}

fun AppState.duplicateSelection() {
    val p = project ?: return
    val ids = selectedIds().toSet()
    val items = p.items.filter { it.id in ids }
    if (items.isEmpty()) return
    clipboard = items
    paste(items.maxOf { it.end })
}

fun AppState.splitAtPlayhead() {
    val p = project ?: return
    val ids = selectedIds().ifEmpty { p.items.filter { time > it.start + 0.02 && time < it.end - 0.02 && it.kind !is ItemKind.Line }.map { it.id } }
    val splittable = { it: Item -> it.kind !is ItemKind.Line && it.kind !is ItemKind.Scene && it.kind !is ItemKind.Visibility }
    val chosen = ids.mapNotNull { id -> p.items.find { it.id == id } }
    val target = chosen.filter { splittable(it) && time > it.start + 0.06 && time < it.end - 0.06 }
    if (target.isEmpty()) {
        toast(
            if (chosen.isNotEmpty() && chosen.all { it.kind is ItemKind.Line }) "セリフは「詳細」でテキストの位置を指定して分割してください"
            else "再生位置にかかっている画像・動画・テロップなどを選んでから分割してください"
        )
        return
    }
    launch {
        // one failing item must not stop the others
        for (it in target) runCatching { cmd("split_at", mapOf("id" to str(it.id), "t" to num(time))) }
    }
}

fun AppState.rippleDelete() {
    val ids = selectedIds()
    if (ids.isEmpty()) return
    run("ripple_delete", mapOf("ids" to enc(ids)))
}

fun AppState.setEndLock(length: Double?) = run("set_end_lock", mapOf("length" to num(length)))

// ---------- preview direct manipulation ----------
suspend fun AppState.refreshBoxesNow() {
    val p = project ?: return
    val r = runCatching { core.call("item_boxes", mapOf("t" to num(time), "w" to num(p.settings.width), "h" to num(p.settings.height))) }.getOrNull() ?: return
    boxes = r["boxes"]?.let { YkJson.decodeFromJsonElement(ListSerializer(ItemBox.serializer()), it) }.orEmpty()
}

fun AppState.refreshBoxes() {
    if (playing) return
    // quiet background refresh: must not touch the busy indicator or toast errors
    boxJob?.cancel()
    boxJob = scopeLaunch { runCatching { refreshBoxesNow() } }
}

/** Move / scale a visual item from the preview. Items with keyframes get a keyframe at the playhead. */
fun AppState.placeItem(item: Item, x: Float, y: Float, scale: Float?) {
    if (item.keyframes.isNotEmpty()) {
        val args = mutableMapOf("id" to str(item.id), "t" to num(time), "x" to num(x), "y" to num(y))
        if (scale != null) args["scale"] = num(scale)
        run("set_keyframe", args)
        return
    }
    val k = when (val k = item.kind) {
        is ItemKind.Image -> k.copy(x = x, y = y, scale = scale ?: k.scale)
        is ItemKind.Video -> k.copy(x = x, y = y, scale = scale ?: k.scale)
        is ItemKind.Telop -> k.copy(style = k.style.copy(x = x, y = y))
        is ItemKind.Shape -> k.copy(x = x, y = y, w = (k.w * (scale ?: 1f)).coerceIn(0.02f, 2f), h = (k.h * (scale ?: 1f)).coerceIn(0.02f, 2f))
        else -> return
    }
    updateItem(item.copy(kind = k))
}

fun AppState.addKeyframe(item: Item, ease: Ease = Ease.EaseInOut) =
    run("set_keyframe", mapOf("id" to str(item.id), "t" to num(time), "ease" to str(enc(ease).jsonPrimitive.content)))

fun AppState.deleteKeyframe(item: Item, localT: Double? = null) =
    run("delete_keyframe", if (localT == null) mapOf("id" to str(item.id), "all" to bool(true)) else mapOf("id" to str(item.id), "local_t" to num(localT)))

fun AppState.keyframePreset(item: Item, preset: String) = run("keyframe_preset", mapOf("id" to str(item.id), "preset" to str(preset)))

fun AppState.autoExpressions(overwrite: Boolean) = launch("表情を選んでいます…") {
    val r = core.call("auto_expressions", mapOf("ids" to enc(selectedIds()), "overwrite" to bool(overwrite)))
    applyState(r)
    toast("表情を ${r["changed"]?.jsonPrimitive?.content ?: 0} 件設定しました")
}

fun AppState.addEffect(effect: EffectKind) =
    addItem(newItemAt(ItemKind.Effect(effect, 0.8f), Layers.EFFECT, when {
        effect == EffectKind.Flash -> 0.5
        effect >= EffectKind.Rain -> 5.0 // weather and film looks last longer
        else -> 1.5
    }))

fun AppState.addShape(shape: ShapeKind) {
    val k = when (shape) {
        ShapeKind.Arrow -> ItemKind.Shape(shape, w = 0.25f, h = 0.12f)
        ShapeKind.Bubble -> ItemKind.Shape(shape, w = 0.35f, h = 0.22f, color = Rgba(40, 40, 50), text = "ここに注目！")
        ShapeKind.Frame, ShapeKind.Circle -> ItemKind.Shape(shape, fill = Rgba(255, 255, 255, 0))
        ShapeKind.Table -> ItemKind.Shape(shape, w = 0.5f, h = 0.35f, color = Rgba(40, 70, 140), text = "項目|A|B\n速さ|速い|ふつう\n値段|高い|安い")
        ShapeKind.BarChart -> ItemKind.Shape(shape, w = 0.5f, h = 0.4f, color = Rgba(60, 130, 240), text = "春=30\n夏=80\n秋=55\n冬=20")
        ShapeKind.Countdown -> ItemKind.Shape(shape, w = 0.2f, h = 0.35f)
    }
    addItem(newItemAt(k, Layers.SHAPE, if (shape == ShapeKind.Countdown) 3.0 else 4.0).copy(animIn = Anim.Pop))
}

// ---------- templates ----------
fun AppState.templates(onResult: (Map<String, SubtitleStyle>) -> Unit) = launch {
    val r = core.call("templates")
    onResult(YkJson.decodeFromJsonElement(MapSerializer(String.serializer(), SubtitleStyle.serializer()), r["templates"]!!))
}

fun AppState.templateCmd(name: String, cmdName: String, onResult: (Map<String, SubtitleStyle>) -> Unit) = launch {
    val r = core.call(cmdName, mapOf("name" to str(name)))
    if (cmdName == "template_apply") {
        applyState(r)
        toast("字幕テンプレート「$name」を適用しました")
        templates(onResult)
    } else {
        onResult(YkJson.decodeFromJsonElement(MapSerializer(String.serializer(), SubtitleStyle.serializer()), r["templates"]!!))
    }
}

// ---------- library ----------
class LibraryResult(val assets: List<Asset>, val total: Int, val tags: List<String>)

fun AppState.scanLibrary(kind: String, query: String, onResult: (LibraryResult) -> Unit) = launch {
    val r = core.call("library_scan", mapOf("kind" to str(kind), "query" to str(query)))
    onResult(
        LibraryResult(
            YkJson.decodeFromJsonElement(ListSerializer(Asset.serializer()), r["assets"]!!),
            r["total"]?.jsonPrimitive?.content?.toIntOrNull() ?: 0,
            YkJson.decodeFromJsonElement(ListSerializer(String.serializer()), r["tags"]!!),
        )
    )
}

fun AppState.setLibraryDirs(dirs: List<String>) = launch {
    core.call("library_dirs", mapOf("dirs" to enc(dirs)))
    config = config.copy(libraryDirs = dirs)
}

fun AppState.tagAsset(path: String, tags: List<String>) = launch {
    core.call("library_tag", mapOf("path" to str(path), "tags" to enc(tags)))
    config = config.copy(assetTags = config.assetTags + (path to tags))
}

fun AppState.insertAsset(a: Asset) {
    when (a.kind) {
        "image" -> addItem(newItemAt(ItemKind.Image(path = a.path), Layers.IMAGE, 4.0))
        "video" -> addVideoToTimeline(a.path)
        "audio" -> addItem(newItemAt(ItemKind.Se(path = a.path), Layers.SE, 1.5))
        "bgm" -> addItem(newItemAt(ItemKind.Bgm(path = a.path), Layers.BGM, (project?.duration ?: 10.0).coerceAtLeast(5.0)).copy(start = 0.0))
        else -> toast("この種類は追加できません")
    }
}

// ---------- thumbnail ----------
fun AppState.loadThumbnail(onResult: (ThumbSpec) -> Unit) = launch {
    onResult(YkJson.decodeFromJsonElement(ThumbSpec.serializer(), core.call("thumbnail_get")["thumbnail"]!!))
}

fun AppState.saveThumbnailSpec(spec: ThumbSpec) = run("thumbnail_set", mapOf("thumbnail" to enc(spec)))

/** Renders the thumbnail to [path]; [onDone] receives the path (used for the in-dialog preview too). */
fun AppState.renderThumbnail(spec: ThumbSpec, path: String, w: Int = 1280, h: Int = 720, onDone: (String) -> Unit = {}) = launch {
    core.call("thumbnail_render", mapOf("thumbnail" to enc(spec), "path" to str(path), "w" to num(w), "h" to num(h)))
    onDone(path)
}

// ---------- export queue ----------
fun AppState.enqueueExport(opt: ExportOptions) = launch {
    core.call("export_enqueue", mapOf("options" to enc(opt)))
    toast("書き出しキューに追加しました。編集を続けられます")
    pollQueue()
}

fun AppState.pollQueue() {
    if (queueJob?.isActive == true) return
    queueJob = scopeLaunch {
        while (isActive) {
            val r = runCatching { core.call("export_queue") }.getOrNull() ?: break
            val before = exportJobs.associateBy { it.id }
            exportJobs = YkJson.decodeFromJsonElement(ListSerializer(ExportJob.serializer()), r["jobs"]!!)
            for (j in exportJobs) {
                val was = before[j.id]?.status
                if (was != null && was != j.status) when (j.status) {
                    "done" -> toast("書き出し完了: ${j.name}")
                    "error" -> toast("書き出し失敗: ${j.name} — ${j.error}")
                }
            }
            if (exportJobs.none { it.status == "waiting" || it.status == "running" }) break
            delay(500)
        }
    }
}

fun AppState.cancelQueued(id: String) = launch { core.call("export_queue_cancel", mapOf("id" to str(id))); pollQueue() }
fun AppState.clearQueue() = launch {
    val r = core.call("export_queue_clear")
    exportJobs = YkJson.decodeFromJsonElement(ListSerializer(ExportJob.serializer()), r["jobs"]!!)
}

// ---------- crash recovery ----------
suspend fun AppState.loadAutosaves() {
    val r = runCatching { core.call("autosave_list") }.getOrNull() ?: return
    autosaves = YkJson.decodeFromJsonElement(ListSerializer(AutosaveEntry.serializer()), r["autosaves"]!!)
}

fun AppState.restoreAutosave(a: AutosaveEntry) = launch("復元中…") {
    cmd("autosave_restore", mapOf("file" to str(a.file)))
    autosaves = autosaves - a
    time = 0.0
    screen = Screen.Editor
    toast("「${a.name}」を復元しました。保存するまで元のファイルは変わりません")
}

fun AppState.discardAutosave(a: AutosaveEntry) = launch {
    core.call("autosave_discard", mapOf("file" to str(a.file)))
    autosaves = autosaves - a
}

// ---------- updates ----------
fun AppState.appVersion(): String = info?.get("version")?.jsonPrimitive?.content ?: APP_VERSION_FALLBACK

suspend fun AppState.checkUpdate(silent: Boolean) {
    val r = runCatching {
        core.call("check_update", mapOf("current" to str(appVersion()), "platform" to str(if (platform.isDesktop) "windows" else "android"), "async" to bool(true)))
        var res: JsonObject? = null
        for (i in 0 until 60) {
            delay(250)
            val st = core.call("update_check_result")
            if (st["done"]?.jsonPrimitive?.booleanOrNull == true) { res = st["result"] as? JsonObject; break }
        }
        res ?: throw IllegalStateException("タイムアウト")
    }
    r.onSuccess {
        val err = it["error"]
        if (err != null) {
            if (!silent) toast("更新を確認できませんでした: ${err.jsonPrimitive.content}")
            return
        }
        val u = YkJson.decodeFromJsonElement(UpdateInfo.serializer(), it)
        update = u
        if (!silent && !u.available) toast("最新バージョンです（v${u.current}）")
    }.onFailure { if (!silent) toast("更新を確認できませんでした: ${it.message}") }
}

fun AppState.installUpdate() {
    val u = update ?: return
    val url = u.asset
    if (url == null || !platform.isDesktop) {
        platform.openUrl(u.url)
        return
    }
    launch {
        val dest = core.call("download_update", mapOf("url" to str(url)))["path"]!!.jsonPrimitive.content
        updateProgress = 0f
        while (true) {
            delay(300)
            val s: JsonObject = core.call("update_status")
            val done = s["done"]?.jsonPrimitive?.longOrNull ?: 0
            val total = s["total"]?.jsonPrimitive?.longOrNull ?: 0
            updateProgress = if (total > 0) done.toFloat() / total else 0f
            if (s["running"]?.jsonPrimitive?.booleanOrNull != true) {
                updateProgress = null
                s["error"]?.let { e -> toast("アップデートのダウンロードに失敗しました（今のバージョンのまま使えます）: ${e.jsonPrimitive.content}"); return@launch }
                break
            }
        }
        if (dirty) runCatching { core.call("autosave") }
        // checked at the next start: tells the user when the update did not arrive
        runCatching { core.call("update_begin", mapOf("version" to str(u.latest))) }
        toast("インストーラーを起動します…")
        platform.launchInstaller(dest)
    }
}

// ---------- AI 2.0 ----------
private suspend fun AppState.stageAi(r: JsonObject, note: String) {
    val res = YkJson.decodeFromJsonElement(AiResult.serializer(), r)
    aiChat.add(ChatMessage("assistant", buildString {
        res.outline?.let { append("【構成案】\n$it\n\n") }
        append(res.explanation.ifBlank { note })
    }))
    setPending(res)
    aiOpen = true
}

fun AppState.aiGenerate(theme: String, minutes: Double, tone: String, polish: Boolean) {
    aiChat.add(ChatMessage("user", "テーマ「$theme」で約${minutes}分の${tone}動画を作って"))
    aiThinking = true
    aiOpen = true
    watchAi()
    scopeLaunch {
        try {
            stageAi(core.call("ai_generate", mapOf("theme" to str(theme), "minutes" to num(minutes), "tone" to str(tone), "polish" to bool(polish))), "台本を作成しました。")
        } catch (e: Exception) {
            aiChat.add(ChatMessage("assistant", "⚠ ${e.message}"))
        } finally {
            aiThinking = false
        }
    }
}

fun AppState.aiRewrite(instruction: String) {
    val ids = selectedIds()
    if (ids.isEmpty()) {
        toast("タイムラインで書き換えたい範囲を選んでください（Ctrl/Shift+クリックで複数）")
        return
    }
    aiChat.add(ChatMessage("user", "選択した ${ids.size} 件を「$instruction」"))
    aiThinking = true
    aiOpen = true
    watchAi()
    scopeLaunch {
        try {
            stageAi(core.call("ai_rewrite", mapOf("ids" to enc(ids), "instruction" to str(instruction))), "選択範囲を書き換えました。")
        } catch (e: Exception) {
            aiChat.add(ChatMessage("assistant", "⚠ ${e.message}"))
        } finally {
            aiThinking = false
        }
    }
}

class YoutubeKit(val titles: List<String>, val description: String, val tags: List<String>, val thumbTexts: List<String>, val chapters: String)

fun AppState.aiYoutube(onResult: (YoutubeKit) -> Unit) = launch("投稿素材を作成中…") {
    val r = core.call("ai_youtube")
    fun list(k: String) = r[k]?.let { runCatching { YkJson.decodeFromJsonElement(ListSerializer(String.serializer()), it) }.getOrNull() }.orEmpty()
    fun s(k: String) = r[k]?.jsonPrimitive?.content.orEmpty()
    onResult(YoutubeKit(list("titles"), s("description"), list("tags"), list("thumbnail_texts"), s("chapters")))
}

@Suppress("unused")
private fun JsonObject.d(k: String) = this[k]?.jsonPrimitive?.doubleOrNull
