package studio.yukkuri.ui

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import studio.yukkuri.data.*

@Composable
private fun Section(title: String) {
    Text(title, style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.primary, modifier = Modifier.padding(top = 8.dp))
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun ExportDialog(state: AppState, onClose: () -> Unit) {
    val p = state.project ?: return
    var encoders by remember { mutableStateOf(listOf("libx264")) }
    var ffmpeg by remember { mutableStateOf(true) }
    LaunchedEffect(Unit) {
        runCatching {
            val r = state.core.call("encoders")
            encoders = r["encoders"]!!.jsonArray.map { it.jsonPrimitive.content }.ifEmpty { listOf("libx264") }
            ffmpeg = r["ffmpeg"]?.jsonPrimitive?.booleanOrNull ?: false
        }
    }
    var path by remember { mutableStateOf(state.projectPath?.substringBeforeLast('.')?.plus(".mp4") ?: "") }
    var encoder by remember { mutableStateOf(state.config.defaultEncoder) }
    var res by remember { mutableStateOf("project") }
    var fps by remember { mutableStateOf(p.settings.fps) }
    var crf by remember { mutableStateOf(18f) }
    var loud by remember { mutableStateOf(true) }
    var srt by remember { mutableStateOf(true) }
    var vertical by remember { mutableStateOf(false) }
    var format by remember { mutableStateOf("") }
    var range by remember { mutableStateOf(false) }
    var from by remember { mutableStateOf(state.time.coerceAtMost((p.duration - 1).coerceAtLeast(0.0))) }
    var to by remember { mutableStateOf(p.duration) }
    var findings by remember { mutableStateOf<List<Finding>>(emptyList()) }
    LaunchedEffect(p) { state.preflight { findings = it } }
    val st = state.exportStatus
    val encoderNames = mapOf(
        "auto" to "自動（GPU があればハードウェア）", "libx264" to "H.264 (CPU・高画質)", "libx265" to "H.265/HEVC 10bit (CPU)", "h264_nvenc" to "H.264 NVIDIA NVENC (高速)",
        "hevc_nvenc" to "HEVC NVIDIA NVENC 10bit", "av1_nvenc" to "AV1 NVIDIA NVENC", "h264_qsv" to "H.264 Intel QSV", "hevc_qsv" to "HEVC Intel QSV",
        "h264_amf" to "H.264 AMD AMF", "hevc_amf" to "HEVC AMD AMF", "libsvtav1" to "AV1 SVT (CPU・高圧縮)", "prores_ks" to "ProRes 422 HQ (編集用 .mov)",
    )
    AlertDialog(
        onDismissRequest = { if (st?.running != true) onClose() },
        icon = { Icon(Icons.Filled.Movie, null) },
        title = { Text("動画を書き出す") },
        text = {
            Column(Modifier.widthIn(max = 520.dp).fillMaxWidth().verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                if (!ffmpeg) Text("⚠ ffmpeg が見つかりません（インストーラー版には同梱されています）", color = MaterialTheme.colorScheme.error)
                if (findings.isNotEmpty()) {
                    val errors = findings.count { it.level == "error" }
                    Surface(shape = RoundedCornerShape(16.dp), color = if (errors > 0) MaterialTheme.colorScheme.errorContainer else MaterialTheme.colorScheme.surfaceContainerHighest) {
                        Column(Modifier.fillMaxWidth().padding(8.dp)) {
                            Text(if (errors > 0) "書き出す前に確認してください" else "書き出し前チェック", style = MaterialTheme.typography.titleSmall)
                            findings.sortedBy { listOf("error", "warning").indexOf(it.level).let { i -> if (i < 0) 9 else i } }.take(5).forEach { f -> FindingRow(state, f, onClose) }
                            if (findings.size > 5) TextButton(onClick = { state.showFindings = "書き出し前チェック" to findings; onClose() }) { Text("ほか ${findings.size - 5} 件を見る") }
                        }
                    }
                } else Text("✓ 書き出し前チェック: 問題ありません", color = MaterialTheme.colorScheme.primary, style = MaterialTheme.typography.bodySmall)
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    listOf("" to "動画", "gif" to "GIF", "audio" to "音声だけ").forEach { (f, l) ->
                        FilterChip(selected = format == f, onClick = {
                            format = f
                            val ext = when (f) { "gif" -> "gif"; "audio" -> "wav"; else -> if (encoder == "prores_ks") "mov" else "mp4" }
                            if (path.isNotBlank()) path = path.substringBeforeLast('.') + "." + ext
                            // a whole video as GIF is far too large
                            if (f == "gif" && !range && p.duration > 15) { range = true; to = (from + 5).coerceAtMost(p.duration) }
                        }, label = { Text(l) })
                    }
                }
                Row(verticalAlignment = Alignment.CenterVertically) {
                    OutlinedTextField(path, { path = it }, label = { Text("保存先") }, singleLine = true, modifier = Modifier.weight(1f))
                    IconButton(onClick = {
                        state.launch { state.platform.pickSave("書き出し先", p.name, when (format) { "gif" -> "gif"; "audio" -> "wav"; else -> if (encoder == "prores_ks") "mov" else "mp4" })?.let { path = it } }
                    }) { Icon(Icons.Filled.FolderOpen, "参照") }
                }
                SwitchRow("一部分だけ書き出す", range) { range = it }
                if (range) {
                    NumberField("開始 (秒)", from) { from = it.coerceIn(0.0, p.duration) }
                    NumberField("終了 (秒)", to) { to = it.coerceIn(0.0, p.duration) }
                    if (to - from < 0.1) Text("終了は開始より後にしてください", color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodySmall)
                }
                if (format == "") EnumDropdown("エンコーダー", encoder, encoders, { encoderNames[it] ?: it }, { encoder = it })
                if (format == "") EnumDropdown(
                    "解像度", res, listOf("project", "1080", "1440", "2160", "4320"),
                    { if (it == "project") "プロジェクト (${p.settings.width}×${p.settings.height})" else mapOf("1080" to "FHD (1080p)", "1440" to "WQHD (1440p)", "2160" to "4K (2160p)", "4320" to "8K (4320p)")[it] ?: it }, { res = it },
                )
                if (format == "") EnumDropdown("フレームレート", fps, listOf(24, 30, 60, 120), { "$it fps" }, { fps = it })
                if (format == "") LabeledSlider("画質 (CRF/CQ: 小さいほど高画質)", crf, 0f..40f) { crf = it }
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Switch(loud, { loud = it }); Spacer(Modifier.width(8.dp)); Text("ラウドネス自動調整 (${p.settings.targetLufs} LUFS)")
                }
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Switch(srt, { srt = it }); Spacer(Modifier.width(8.dp)); Text("字幕(SRT)と YouTube チャプターも出力")
                }
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Switch(vertical, { vertical = it }); Spacer(Modifier.width(8.dp))
                    Column {
                        Text("ショート動画 (9:16 縦型)")
                        Text("画面を縦に再構成し、字幕を大きく下部に配置します", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                }
                if (format == "gif") Text("GIF は音が出ません。幅 640・15fps で書き出します。短い場面向けです。", style = MaterialTheme.typography.bodySmall)
                TextButton(onClick = { onClose(); state.showBundle = true }) { Icon(Icons.Filled.FolderZip, null); Spacer(Modifier.width(6.dp)); Text("サムネイルや字幕もまとめて書き出す") }
                if (st != null) {
                    val prog = if (st.total > 0) st.done.toFloat() / st.total else 0f
                    if (st.running) {
                        LinearWavyProgressIndicator(progress = { prog }, modifier = Modifier.fillMaxWidth())
                        Text("${st.done} / ${st.total} フレーム (${(prog * 100).toInt()}%)")
                    }
                    st.error?.let { Text("エラー: $it", color = MaterialTheme.colorScheme.error) }
                    st.finishedPath?.let {
                        Text("完了しました: $it", color = MaterialTheme.colorScheme.primary)
                        TextButton(onClick = { state.platform.reveal(it) }) { Text("フォルダを開く") }
                    }
                }
            }
        },
        confirmButton = {
            if (st?.running == true) {
                TextButton(onClick = { state.cancelExport() }) { Text("キャンセル") }
            } else {
                val opts = {
                    val h = res.toIntOrNull()
                    val w = h?.let { (it.toLong() * p.settings.width / p.settings.height).toInt() and 1.inv() }
                    ExportOptions(path = path, encoder = encoder, crf = crf.toInt(), width = w, height = h, fps = fps, normalizeLoudness = loud, writeSrt = srt, writeChapters = srt, vertical = vertical,
                        format = format, start = if (range) from else null, end = if (range) to else null).let {
                        if (format == "gif") it.copy(width = 640, height = (640L * p.settings.height / p.settings.width.coerceAtLeast(1)).toInt() / 2 * 2, fps = 15, writeSrt = false, writeChapters = false) else it
                    }
                }
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    OutlinedButton(onClick = { state.enqueueExport(opts()); onClose() }, enabled = path.isNotBlank() && (!range || to - from >= 0.1)) { Text("キューに追加") }
                    Button(onClick = { state.startExport(opts()) }, enabled = path.isNotBlank() && (!range || to - from >= 0.1), shapes = ButtonDefaults.shapes()) { Text("書き出し開始") }
                }
            }
        },
        dismissButton = { if (st?.running != true) TextButton(onClick = onClose) { Text("閉じる") } },
    )
}

private val AI_MODELS = mapOf(
    "claude-opus-5-6" to "Opus 5.6（おすすめ）", "claude-sonnet-5-6" to "Sonnet 5.6（速い・安い）", "claude-haiku-5-5" to "Haiku 5.5（いちばん安い）",
    "claude-fable-5-2" to "Fable 5.2（最高性能・高め）", "claude-opus-5-5" to "Opus 5.5（前の世代）", "claude-sonnet-5-5" to "Sonnet 5.5（前の世代）",
)
private val AI_NOTES = mapOf(
    "claude-opus-5-6" to "このモデルは、API 側で会話データを30日間保存する設定の組織でだけ使えます。エラーになるときは Opus 5.5 を選んでください。",
    "claude-fable-5-2" to "このモデルは、API 側で会話データを30日間保存する設定の組織でだけ使えます。",
)

@OptIn(ExperimentalMaterial3ExpressiveApi::class, ExperimentalMaterial3Api::class)
@Composable
fun SettingsDialog(state: AppState, onClose: () -> Unit) {
    var c by remember { mutableStateOf(state.config) }
    var tab by remember { mutableStateOf(state.settingsTab) }
    var test by remember { mutableStateOf<String?>(null) }
    AlertDialog(
        onDismissRequest = onClose,
        icon = { Icon(Icons.Filled.Settings, null) },
        title = { Text("設定") },
        text = {
            Column(Modifier.widthIn(max = 560.dp).fillMaxWidth().heightIn(max = 560.dp)) {
                PrimaryTabRow(selectedTabIndex = tab) {
                    listOf("音声", "AI", "辞書", "一般").forEachIndexed { i, t -> Tab(selected = tab == i, onClick = { tab = i }, text = { Text(t) }) }
                }
                Column(Modifier.verticalScroll(rememberScrollState()).padding(top = 12.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    when (tab) {
                        0 -> {
                            Section("ゆっくりボイス（棒読みちゃん連携）")
                            Text(
                                "棒読みちゃんのフォルダに Plugin_YukkuriStudio.dll を入れて有効にするか、下でフォルダを指定してください（指定すると自動でブリッジを起動します）。",
                                style = MaterialTheme.typography.bodySmall,
                            )
                            Row(verticalAlignment = Alignment.CenterVertically) {
                                OutlinedTextField(c.engines.bouyomiDir, { c = c.copy(engines = c.engines.copy(bouyomiDir = it)) }, label = { Text("棒読みちゃんのフォルダ") }, singleLine = true, modifier = Modifier.weight(1f))
                                IconButton(onClick = { state.launch { state.platform.pickDirectory("棒読みちゃんのフォルダ")?.let { c = c.copy(engines = c.engines.copy(bouyomiDir = it)) } } }) { Icon(Icons.Filled.FolderOpen, "参照") }
                            }
                            OutlinedButton(onClick = {
                                state.launch {
                                    val dir = c.engines.bouyomiDir.ifBlank { state.platform.pickDirectory("棒読みちゃんのフォルダ") ?: "" }
                                    if (dir.isBlank()) return@launch
                                    val r = state.core.call("install_bouyomi_plugin", mapOf("dir" to str(dir)))
                                    c = c.copy(engines = c.engines.copy(bouyomiDir = dir))
                                    val removed = r["removed"]?.jsonArray?.size ?: 0
                                    val pending = r["pending_delete"]?.jsonArray?.size ?: 0
                                    val active = r["plugin_active"]?.jsonPrimitive?.booleanOrNull == true
                                    val compileErr = r["compile_error"]?.jsonPrimitive?.let { if (it.isString) it.content else null }
                                    test = buildString {
                                        append("プラグイン v" + r["version"]?.jsonPrimitive?.content + " を導入しました")
                                        if (removed + pending > 0) append("（旧バージョン ${removed + pending} 件を削除）")
                                        append("。棒読みちゃんを起動しました。")
                                        if (active) append("接続OK：ゆっくりボイスが使えます。")
                                        else append("棒読みちゃんの「プラグイン」タブで「Yukkuri Studio 連携」にチェックを入れてください。")
                                        if (compileErr != null) append("\n※ この PC でのビルドに失敗したため同梱版を使用しました:\n" + compileErr.take(600))
                                    }
                                    state.checkBouyomi()
                                }
                            }) { Text("棒読みちゃんにプラグインを導入・更新") }
                            OutlinedTextField(c.engines.bouyomiAddr, { c = c.copy(engines = c.engines.copy(bouyomiAddr = it)) }, label = { Text("プラグインのアドレス") }, singleLine = true, modifier = Modifier.fillMaxWidth())
                            Row(verticalAlignment = Alignment.CenterVertically) {
                                OutlinedButton(onClick = {
                                    state.launch {
                                        state.core.call("set_config", mapOf("config" to enc(c)))
                                        val r = state.core.call("preview_voice", mapOf("character" to str(state.project?.characters?.firstOrNull()?.id ?: "reimu"), "text" to str("ゆっくりしていってね")))
                                        test = "エンジン: " + r["engine"]?.jsonPrimitive?.content
                                        state.checkBouyomi()
                                    }
                                }) { Text("テスト再生") }
                                Spacer(Modifier.width(12.dp))
                                Text(test ?: if (state.bouyomiConnected == true) "接続中" else "未接続")
                            }
                            Section("VOICEVOX")
                            OutlinedTextField(c.engines.voicevoxUrl, { c = c.copy(engines = c.engines.copy(voicevoxUrl = it)) }, label = { Text("VOICEVOX エンジン URL") }, singleLine = true, modifier = Modifier.fillMaxWidth())
                            Row(verticalAlignment = Alignment.CenterVertically) {
                                Switch(c.engines.bouyomiAutostart, { c = c.copy(engines = c.engines.copy(bouyomiAutostart = it)) })
                                Spacer(Modifier.width(8.dp))
                                Text("棒読みちゃんを自動で起動する（アプリ起動時・音声合成時）")
                            }
                            Row(verticalAlignment = Alignment.CenterVertically) {
                                Switch(c.engines.fallbackBuiltin, { c = c.copy(engines = c.engines.copy(fallbackBuiltin = it)) })
                                Spacer(Modifier.width(8.dp))
                                Text("接続できない時は内蔵音声で仮合成する")
                            }
                        }
                        1 -> {
                            Section("AI 共作（Claude）")
                            OutlinedTextField(
                                c.ai.apiKey, { c = c.copy(ai = c.ai.copy(apiKey = it.trim())) }, label = { Text("Anthropic API キー") }, singleLine = true,
                                visualTransformation = PasswordVisualTransformation(), modifier = Modifier.fillMaxWidth(),
                            )
                            EnumDropdown("モデル", c.ai.model, listOf("claude-opus-5-6", "claude-sonnet-5-6", "claude-haiku-5-5", "claude-fable-5-2", "claude-opus-5-5", "claude-sonnet-5-5"), { AI_MODELS[it] ?: it }, { c = c.copy(ai = c.ai.copy(model = it)) })
                            EnumDropdown("思考の深さ", c.ai.effort, listOf("low", "medium", "high", "xhigh", "max"), { it }, { c = c.copy(ai = c.ai.copy(effort = it)) })
                            Text(AI_NOTES[c.ai.model] ?: "", style = MaterialTheme.typography.bodySmall)
                            Text("API キーはこの PC の設定ファイルにのみ保存されます。", style = MaterialTheme.typography.bodySmall)
                        }
                        2 -> {
                            Section("ユーザー辞書（表記 → 読み）")
                            var w by remember { mutableStateOf("") }
                            var r by remember { mutableStateOf("") }
                            Row(verticalAlignment = Alignment.CenterVertically) {
                                OutlinedTextField(w, { w = it }, label = { Text("表記") }, singleLine = true, modifier = Modifier.weight(1f))
                                Spacer(Modifier.width(8.dp))
                                OutlinedTextField(r, { r = it }, label = { Text("読み（ひらがな）") }, singleLine = true, modifier = Modifier.weight(1f))
                                IconButton(onClick = {
                                    if (w.isNotBlank() && r.isNotBlank()) {
                                        c = c.copy(userDict = c.userDict + (w.trim() to r.trim())); w = ""; r = ""
                                    }
                                }) { Icon(Icons.Filled.Add, "追加") }
                            }
                            c.userDict.entries.sortedBy { it.key }.forEach { (k, v) ->
                                ListItem(
                                    headlineContent = { Text(k) }, supportingContent = { Text(v) },
                                    trailingContent = { IconButton(onClick = { c = c.copy(userDict = c.userDict - k) }) { Icon(Icons.Filled.Delete, "削除") } },
                                )
                            }
                        }
                        else -> {
                            Section("表示")
                            EnumDropdown("テーマ", c.theme, listOf("system", "light", "dark"), { mapOf("system" to "システムに合わせる", "light" to "ライト", "dark" to "ダーク")[it]!! }, { c = c.copy(theme = it) })
                            LabeledSlider("自動保存の間隔（秒）", c.autosaveSeconds.toFloat(), 15f..600f) { c = c.copy(autosaveSeconds = it.toInt()) }
                            SwitchRow("再生が追いつかないとき、プレビューを自動で軽くする", c.autoQuality, "書き出しの画質には影響しません") { c = c.copy(autoQuality = it) }
                            SwitchRow("削除したら後ろを詰める", c.ripple) { c = c.copy(ripple = it) }
                            Section("GPU")
                            val g = state.gpu
                            if (g == null || !g.available) {
                                Text("GPU が見つかりませんでした。CPU で処理します。", style = MaterialTheme.typography.bodySmall)
                            } else {
                                Text("${g.name}（${g.backend}）" + if (g.hardware) "" else " ※ソフトウェア描画", style = MaterialTheme.typography.bodyMedium)
                                var gpuOn by remember { mutableStateOf(g.enabled) }
                                Row(verticalAlignment = Alignment.CenterVertically) {
                                    Switch(gpuOn, {
                                        gpuOn = it
                                        state.launch { state.core.call("set_gpu", mapOf("enabled" to bool(it))); state.info = state.core.call("version") }
                                    }, enabled = g.hardware)
                                    Spacer(Modifier.width(8.dp))
                                    Text("書き出しで GPU を使う（色変換・ハードウェアエンコード）", style = MaterialTheme.typography.bodySmall)
                                }
                            }
                            state.info?.let { i ->
                                Section("情報")
                                Text("コア v${i["version"]?.jsonPrimitive?.content} ・ 辞書 ${i["dictionary"]} ・ フォント ${i["font"]} ・ 再生 ${i["playback"]}", style = MaterialTheme.typography.bodySmall)
                                Text("ffmpeg: ${i["ffmpeg"]?.jsonPrimitive?.content}", style = MaterialTheme.typography.bodySmall)
                            }
                        }
                    }
                }
            }
        },
        confirmButton = { Button(onClick = { state.saveConfig(c); onClose() }) { Text("保存") } },
        dismissButton = { TextButton(onClick = onClose) { Text("キャンセル") } },
    )
}

@Composable
fun CharacterDialog(state: AppState, initial: Character, onClose: () -> Unit) {
    var c by remember { mutableStateOf(initial) }
    val isNew = state.project?.characters?.none { it.id == initial.id } == true
    AlertDialog(
        onDismissRequest = onClose,
        icon = { Icon(Icons.Filled.Face, null) },
        title = { Text(if (isNew) "キャラクターを追加" else "キャラクター: ${initial.name}") },
        text = {
            Column(Modifier.widthIn(max = 520.dp).fillMaxWidth().heightIn(max = 560.dp).verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                if (isNew) OutlinedTextField(c.id, { c = c.copy(id = it.filter { ch -> ch.isLetterOrDigit() || ch == '_' }) }, label = { Text("ID（英数字）") }, singleLine = true, modifier = Modifier.fillMaxWidth())
                OutlinedTextField(c.name, { c = c.copy(name = it) }, label = { Text("表示名") }, singleLine = true, modifier = Modifier.fillMaxWidth())
                Section("声")
                EnumDropdown("エンジン", c.voice.engine, VoiceEngineKind.entries, { it.label }, { c = c.copy(voice = c.voice.copy(engine = it)) })
                if (c.voice.engine == VoiceEngineKind.Bouyomi) {
                    EnumDropdown(
                        "声質", c.voice.voice, listOf("f1", "f2", "m1", "m2", "r1", "imd1", "dvd", "jgr"),
                        { mapOf("f1" to "女性1（ゆっくり）", "f2" to "女性2", "m1" to "男性1", "m2" to "男性2", "r1" to "ロボット", "imd1" to "中性", "dvd" to "機械", "jgr" to "特殊")[it] ?: it },
                        { c = c.copy(voice = c.voice.copy(voice = it)) },
                    )
                } else if (c.voice.engine == VoiceEngineKind.Builtin) {
                    val ids = BUILTIN_VOICES.map { it.first }
                    val cur = c.voice.voice.takeIf { it in ids } ?: "yukkuri"
                    EnumDropdown("声", cur, ids, { id -> BUILTIN_VOICES.first { it.first == id }.second }, { c = c.copy(voice = c.voice.copy(voice = it)) })
                } else {
                    OutlinedTextField(c.voice.voice, { c = c.copy(voice = c.voice.copy(voice = it)) }, label = { Text("話者 ID") }, singleLine = true, modifier = Modifier.fillMaxWidth())
                }
                TextButton(onClick = { state.previewCharacterVoice(c) }) { Icon(Icons.Filled.Hearing, null); Spacer(Modifier.width(6.dp)); Text("この声で試聴") }
                LabeledSlider("話速", c.voice.speed.toFloat(), 50f..300f) { c = c.copy(voice = c.voice.copy(speed = it.toInt())) }
                LabeledSlider("高さ", c.voice.pitch.toFloat(), 50f..200f) { c = c.copy(voice = c.voice.copy(pitch = it.toInt())) }
                LabeledSlider("音量", c.voice.volume.toFloat(), 0f..200f) { c = c.copy(voice = c.voice.copy(volume = it.toInt())) }
                LabeledSlider("表情を声に出す", c.voice.emotion, 0f..1f, { if (it < 0.01f) "なし" else (it * 100).toInt().toString() + "%" }) { c = c.copy(voice = c.voice.copy(emotion = it)) }
                Section("見た目")
                EnumDropdown("位置", c.side, Side.entries, { mapOf(Side.Left to "左", Side.Right to "右", Side.Center to "中央", Side.Hidden to "非表示")[it]!! }, { c = c.copy(side = it) })
                LabeledSlider("大きさ", c.scale, 0.1f..1f, { (it * 100).toInt().toString() + "%" }) { c = c.copy(scale = it) }
                SwitchRow("左右の向きを反転", c.flip) { c = c.copy(flip = it) }
                ColorField("字幕の文字色", c.color) { c = c.copy(color = it) }
                ColorField("字幕の縁取り色 / テーマ色", c.outline) { c = c.copy(outline = it) }
                when (val a = c.appearance) {
                    is Appearance.Builtin -> {
                        BuiltinPreview(state, c)
                        Text("テンプレート", style = MaterialTheme.typography.labelLarge)
                        Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                            listOf(
                                "霊夢風" to Appearance.Builtin(Rgba(70, 40, 30), Rgba(220, 30, 50), Rgba(255, 228, 205), a.body, HairStyle.Bob, Hat.Ribbon),
                                "魔理沙風" to Appearance.Builtin(Rgba(250, 215, 90), Rgba(30, 30, 40), Rgba(255, 228, 205), a.body, HairStyle.LongHair, Hat.Witch),
                                "ネコ" to Appearance.Builtin(Rgba(120, 170, 230), Rgba(80, 120, 220), Rgba(255, 228, 205), a.body, HairStyle.Twintail, Hat.CatEars),
                                "元気" to Appearance.Builtin(Rgba(110, 70, 40), Rgba(230, 120, 40), Rgba(255, 228, 205), a.body, HairStyle.Ponytail, Hat.Headband),
                            ).forEach { (label, ap) -> SuggestionChip(onClick = { c = c.copy(appearance = ap) }, label = { Text(label) }) }
                        }
                        EnumDropdown("体型", a.body, BodyType.entries.toList(), { it.label }, { c = c.copy(appearance = a.copy(body = it)) })
                        EnumDropdown("髪型", a.hairstyle, HairStyle.entries.toList(), { it.label }, { c = c.copy(appearance = a.copy(hairstyle = it)) })
                        EnumDropdown("頭の飾り", a.hat, Hat.entries.toList(), { it.label }, { c = c.copy(appearance = a.copy(hat = it)) })
                        EnumDropdown("目", a.eyes, Eyes.entries.toList(), { it.label }, { c = c.copy(appearance = a.copy(eyes = it)) })
                        EnumDropdown("小物", a.accessory, Accessory.entries.toList(), { it.label }, { c = c.copy(appearance = a.copy(accessory = it)) })
                        ColorField("髪の色", a.hair) { c = c.copy(appearance = a.copy(hair = it)) }
                        ColorField("リボン・飾りの色", a.accent) { c = c.copy(appearance = a.copy(accent = it)) }
                        ColorField("服の色", a.clothes ?: a.accent) { c = c.copy(appearance = a.copy(clothes = it)) }
                        if (a.clothes != null) TextButton(onClick = { c = c.copy(appearance = a.copy(clothes = null)) }) { Text("服の色を飾りと同じにする") }
                        ColorField("肌の色", a.skin) { c = c.copy(appearance = a.copy(skin = it)) }
                        OutlinedButton(onClick = {
                            state.launch { state.platform.pickDirectory("立ち絵フォルダ（base.png, eyes_open.png, mouth_a.png …）")?.let { c = c.copy(appearance = Appearance.Images(it)) } }
                        }) { Text("立ち絵画像フォルダを使う") }
                        OutlinedButton(onClick = {
                            state.launch { state.platform.pickDirectory("パーツ式立ち絵フォルダ（後・体・顔・髪・眉・目・口・他）")?.let { c = c.copy(appearance = Appearance.Parts(it)) } }
                        }) { Text("パーツ式立ち絵（YMM4 形式）を使う") }
                    }
                    is Appearance.Parts -> {
                        Text("パーツ式立ち絵: ${a.dir}", style = MaterialTheme.typography.bodySmall)
                        Text("後・体・顔・髪・眉・目・口・他 のフォルダ構成（YMM4 / きつね式）。目は自動でまばたき、口は声の大きさに合わせて動きます。表情に合う眉・目・口のパーツを自動で選びます。", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                        OutlinedButton(onClick = { c = c.copy(appearance = Appearance.Builtin(Rgba(70, 40, 30), Rgba(220, 30, 50), Rgba(255, 228, 205))) }) { Text("内蔵キャラクターに戻す") }
                    }
                    is Appearance.Images -> {
                        Text("立ち絵フォルダ: ${a.dir}", style = MaterialTheme.typography.bodySmall)
                        Text("base.png / eyes_open.png / eyes_closed.png / mouth_a,i,u,e,o,n.png（表情別は happy/ 等のサブフォルダ）", style = MaterialTheme.typography.bodySmall)
                        OutlinedButton(onClick = { c = c.copy(appearance = Appearance.Builtin(Rgba(70, 40, 30), Rgba(220, 30, 50), Rgba(255, 228, 205))) }) { Text("内蔵キャラクターに戻す") }
                    }
                }
            }
        },
        confirmButton = { Button(onClick = { state.updateCharacter(c); onClose() }, enabled = c.id.isNotBlank() && c.name.isNotBlank()) { Text("保存") } },
        dismissButton = {
            Row {
                if (!isNew) TextButton(onClick = { state.run("delete_character", mapOf("id" to str(c.id))); onClose() }) { Text("削除") }
                TextButton(onClick = onClose) { Text("キャンセル") }
            }
        },
    )
}

@Composable
fun ScriptDialog(state: AppState, onClose: () -> Unit) {
    var text by remember { mutableStateOf("") }
    var errors by remember { mutableStateOf<List<String>>(emptyList()) }
    LaunchedEffect(Unit) { text = runCatching { state.core.call("script_get")["script"]!!.jsonPrimitive.content }.getOrDefault("") }
    LaunchedEffect(text) {
        kotlinx.coroutines.delay(400)
        val r = runCatching { state.core.call("script_check", mapOf("script" to str(text))) }.getOrNull() ?: return@LaunchedEffect
        errors = if (r["valid"]?.jsonPrimitive?.booleanOrNull == true) emptyList()
        else r["errors"]!!.jsonArray.map { e -> "${e.jsonObject["line"]}行目: ${e.jsonObject["message"]!!.jsonPrimitive.content}" }
    }
    AlertDialog(
        onDismissRequest = onClose,
        icon = { Icon(Icons.Filled.Code, null) },
        title = { Text("YKScript エディタ") },
        text = {
            Column(Modifier.widthIn(max = 760.dp).fillMaxWidth().heightIn(max = 560.dp)) {
                OutlinedTextField(text, { text = it }, textStyle = MaterialTheme.typography.bodySmall.copy(fontFamily = FontFamily.Monospace), modifier = Modifier.fillMaxWidth().weight(1f))
                if (errors.isEmpty()) Text("✓ 構文 OK", color = MaterialTheme.colorScheme.primary)
                else errors.take(5).forEach { Text(it, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodySmall) }
            }
        },
        confirmButton = { Button(onClick = { state.run("script_apply", mapOf("script" to str(text)), "適用中…"); onClose() }, enabled = errors.isEmpty()) { Text("適用") } },
        dismissButton = { TextButton(onClick = onClose) { Text("閉じる") } },
    )
}

@Composable
fun ProjectSettingsDialog(state: AppState, onClose: () -> Unit) {
    val p = state.project ?: return
    var name by remember { mutableStateOf(p.name) }
    var s by remember { mutableStateOf(p.settings) }
    AlertDialog(
        onDismissRequest = onClose,
        icon = { Icon(Icons.Filled.Tune, null) },
        title = { Text("動画設定") },
        text = {
            Column(Modifier.widthIn(max = 520.dp).fillMaxWidth().heightIn(max = 560.dp).verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                OutlinedTextField(name, { name = it }, label = { Text("プロジェクト名") }, singleLine = true, modifier = Modifier.fillMaxWidth())
                EnumDropdown(
                    "解像度", "${s.width}x${s.height}", listOf("1920x1080", "2560x1440", "3840x2160", "7680x4320", "1080x1920", "1080x1080"), { mapOf("1920x1080" to "FHD 1920×1080", "2560x1440" to "WQHD 2560×1440", "3840x2160" to "4K 3840×2160", "7680x4320" to "8K 7680×4320", "1080x1920" to "縦型 1080×1920", "1080x1080" to "正方形 1080×1080")[it] ?: it },
                    { v -> val (w, h) = v.split('x').map(String::toInt); s = s.copy(width = w, height = h) },
                )
                EnumDropdown("フレームレート", s.fps, listOf(24, 30, 60, 120), { "$it fps" }, { s = s.copy(fps = it) })
                LabeledSlider("セリフの間隔（秒）", s.lineGap.toFloat(), 0f..2f, { ((it * 100).toInt() / 100.0).toString() }) { s = s.copy(lineGap = it.toDouble()) }
                LabeledSlider("目標ラウドネス（LUFS）", s.targetLufs.toFloat(), -24f..-9f) { s = s.copy(targetLufs = it.toDouble()) }
                LabeledSlider("BGM 自動ダッキング", s.ducking.toFloat(), 0f..1f, { (it * 100).toInt().toString() + "%" }) { s = s.copy(ducking = it.toDouble()) }
                SwitchRow("話しているキャラを前に出す", s.speakerFocus, "話していないキャラは少し下がって暗くなります") { s = s.copy(speakerFocus = it) }
                SwitchRow("登場・退場を歩いて動かす", s.stageMotion) { s = s.copy(stageMotion = it) }
                Section("字幕")
                EnumDropdown("字幕の動き", s.subtitle.anim, TextAnim.entries, { it.label }, { s = s.copy(subtitle = s.subtitle.copy(anim = it)) })
                EnumDropdown("デザイン", "", SubtitleStyle.presets.map { it.first }, { id -> SubtitleStyle.presets.firstOrNull { it.first == id }?.second ?: "プリセットを選ぶ" }, { id ->
                    s = s.copy(subtitle = SubtitleStyle.preset(id).copy(karaoke = s.subtitle.karaoke, font = s.subtitle.font, ruby = s.subtitle.ruby, showName = s.subtitle.showName))
                })
                EnumDropdown("字幕の背景", s.subtitle.boxStyle, listOf("rounded", "band", "none"), { mapOf("rounded" to "角丸ボックス", "band" to "帯", "none" to "なし")[it] ?: it }, { s = s.copy(subtitle = s.subtitle.copy(boxStyle = it)) })
                LabeledSlider("縁取りの太さ", s.subtitle.outlineWidth * 1000, 0f..15f, { (it.toInt()).toString() }) { s = s.copy(subtitle = s.subtitle.copy(outlineWidth = it / 1000)) }
                LabeledSlider("外側の縁取り（二重縁）", s.subtitle.outline2Width * 1000, 0f..12f, { if (it < 0.5f) "なし" else it.toInt().toString() }) { s = s.copy(subtitle = s.subtitle.copy(outline2Width = it / 1000)) }
                if (s.subtitle.outline2Width > 0f) ColorField("外側の縁取りの色", s.subtitle.outline2Color) { s = s.copy(subtitle = s.subtitle.copy(outline2Color = it)) }
                LabeledSlider("影", s.subtitle.shadow * 1000, 0f..10f, { if (it < 0.5f) "なし" else it.toInt().toString() }) { s = s.copy(subtitle = s.subtitle.copy(shadow = it / 1000)) }
                LabeledSlider("行間", s.subtitle.lineSpacing, 1f..2f, { ((it * 100).toInt() / 100.0).toString() }) { s = s.copy(subtitle = s.subtitle.copy(lineSpacing = it)) }
                LabeledSlider("下からの位置", s.subtitle.bottom * 100, 0f..40f, { it.toInt().toString() + "%" }) { s = s.copy(subtitle = s.subtitle.copy(bottom = it / 100)) }
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Switch(s.subtitle.showName, { s = s.copy(subtitle = s.subtitle.copy(showName = it)) }); Spacer(Modifier.width(8.dp)); Text("キャラクター名（霊夢・魔理沙など）を表示")
                }
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Switch(s.subtitle.ruby, { s = s.copy(subtitle = s.subtitle.copy(ruby = it)) }); Spacer(Modifier.width(8.dp)); Text("{漢字|よみ} の読みをルビ表示")
                }
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text("フォント: " + (s.subtitle.font?.substringAfterLast('/')?.substringAfterLast('\\') ?: "標準（M PLUS Rounded）"), Modifier.weight(1f), style = MaterialTheme.typography.bodySmall)
                    TextButton(onClick = { state.launch { state.platform.pickOpen("字幕フォント", listOf("ttf", "otf", "ttc"))?.let { s = s.copy(subtitle = s.subtitle.copy(font = it)) } } }) { Text("選ぶ") }
                    if (s.subtitle.font != null) TextButton(onClick = { s = s.copy(subtitle = s.subtitle.copy(font = null)) }) { Text("標準に戻す") }
                }
                Text("セリフに \\n と書くと、その位置で改行します。", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                LabeledSlider("文字サイズ", s.subtitle.size, 0.02f..0.12f, { (it * 1000).toInt().toString() }) { s = s.copy(subtitle = s.subtitle.copy(size = it)) }
                LabeledSlider("1 行の最大文字数", s.subtitle.maxChars.toFloat(), 8f..50f) { s = s.copy(subtitle = s.subtitle.copy(maxChars = it.toInt())) }
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Switch(s.subtitle.karaoke, { s = s.copy(subtitle = s.subtitle.copy(karaoke = it)) }); Spacer(Modifier.width(8.dp)); Text("読み上げに合わせて文字を表示（カラオケ）")
                }
                Section("背景")
                when (val b = s.background) {
                    is Background.Gradient -> {
                        ColorField("上", b.top) { s = s.copy(background = b.copy(top = it)) }
                        ColorField("下", b.bottom) { s = s.copy(background = b.copy(bottom = it)) }
                    }
                    is Background.Color -> ColorField("色", b.color) { s = s.copy(background = Background.Color(it)) }
                    is Background.Image -> Text(b.path)
                }
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    OutlinedButton(onClick = { s = s.copy(background = Background.Gradient(Rgba(40, 60, 120), Rgba(12, 16, 40))) }) { Text("グラデーション") }
                    OutlinedButton(onClick = { s = s.copy(background = Background.Color(Rgba(0, 177, 64))) }) { Text("単色") }
                    OutlinedButton(onClick = { state.launch { state.platform.pickOpen("背景画像", listOf("png", "jpg", "jpeg", "webp"))?.let { s = s.copy(background = Background.Image(it)) } } }) { Text("画像") }
                }
            }
        },
        confirmButton = { Button(onClick = { state.updateSettings(s, name); onClose() }) { Text("適用") } },
        dismissButton = { TextButton(onClick = onClose) { Text("キャンセル") } },
    )
}

@Composable
fun ReplaceDialog(state: AppState, onClose: () -> Unit) {
    var from by remember { mutableStateOf("") }
    var to by remember { mutableStateOf("") }
    AlertDialog(
        onDismissRequest = onClose,
        icon = { Icon(Icons.Filled.FindReplace, null) },
        title = { Text("セリフを一括置換") },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedTextField(from, { from = it }, label = { Text("検索") }, singleLine = true)
                OutlinedTextField(to, { to = it }, label = { Text("置換後") }, singleLine = true)
            }
        },
        confirmButton = { Button(onClick = { state.replaceText(from, to); onClose() }, enabled = from.isNotEmpty()) { Text("すべて置換") } },
        dismissButton = { TextButton(onClick = onClose) { Text("キャンセル") } },
    )
}

@Suppress("unused")
private val numberKeyboard = KeyboardOptions(keyboardType = KeyboardType.Number)


@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun RecorderDialog(state: AppState, onClose: () -> Unit) {
    var o by remember { mutableStateOf(state.recordOptions) }
    val st = state.recordStatus
    LaunchedEffect(Unit) { state.pollRecorder(); state.launch { state.core.call("rec_hotkeys") } }
    AlertDialog(
        onDismissRequest = onClose,
        icon = { Icon(Icons.Filled.FiberManualRecord, null, tint = MaterialTheme.colorScheme.error) },
        title = { Text("画面録画") },
        text = {
            Column(Modifier.widthIn(max = 520.dp).fillMaxWidth().verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                if (st.recording) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        LoadingIndicator(Modifier.size(36.dp))
                        Spacer(Modifier.width(12.dp))
                        Column {
                            Text((if (st.replay) "リプレイバッファ記録中 " else "録画中 ") + formatTime(st.seconds), style = MaterialTheme.typography.titleMedium)
                            Text("${st.capture} / ${st.encoder}", style = MaterialTheme.typography.bodySmall)
                        }
                    }
                } else {
                    EnumDropdown("対象", o.source, listOf("screen", "window"), { if (it == "screen") "画面全体" else "ウィンドウ" }, { o = o.copy(source = it) })
                    if (o.source == "screen") {
                        EnumDropdown("モニター", o.monitor, listOf(0, 1, 2, 3), { "モニター ${it + 1}" }, { o = o.copy(monitor = it) })
                    } else {
                        OutlinedTextField(o.window, { o = o.copy(window = it) }, label = { Text("ウィンドウのタイトル（例: Minecraft）") }, singleLine = true, modifier = Modifier.fillMaxWidth())
                    }
                    EnumDropdown("フレームレート", o.fps, listOf(30, 60, 120), { "$it fps" }, { o = o.copy(fps = it) })
                    LabeledSlider("画質（小さいほど高画質）", o.quality.toFloat(), 14f..32f) { o = o.copy(quality = it.toInt()) }
                    Row(verticalAlignment = Alignment.CenterVertically) { Switch(o.systemAudio, { o = o.copy(systemAudio = it) }); Spacer(Modifier.width(8.dp)); Text("パソコンの音を録音") }
                    Row(verticalAlignment = Alignment.CenterVertically) { Switch(o.microphone, { o = o.copy(microphone = it) }); Spacer(Modifier.width(8.dp)); Text("マイクを録音（別トラック）") }
                    Row(verticalAlignment = Alignment.CenterVertically) { Switch(o.replay, { o = o.copy(replay = it) }); Spacer(Modifier.width(8.dp)); Text("リプレイバッファ（直近だけ保持）") }
                    if (o.replay) LabeledSlider("保持する秒数", o.replaySeconds.toFloat(), 15f..600f) { o = o.copy(replaySeconds = it.toInt()) }
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text("保存先: " + o.outDir.ifBlank { "ビデオ\\YukkuriStudio" }, Modifier.weight(1f), style = MaterialTheme.typography.bodySmall)
                        TextButton(onClick = { state.launch { state.platform.pickDirectory("録画の保存先")?.let { o = o.copy(outDir = it) } } }) { Text("変更") }
                    }
                }
                Text("ショートカット: Ctrl+Shift+F9 で録画開始/停止、Ctrl+Shift+F10 でリプレイ保存（他のアプリを操作中でも使えます）", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                st.error?.let { Text("エラー: $it", color = MaterialTheme.colorScheme.error) }
                st.lastFile?.let { f ->
                    Surface(shape = RoundedCornerShape(16.dp), color = MaterialTheme.colorScheme.secondaryContainer) {
                        Row(Modifier.padding(12.dp), verticalAlignment = Alignment.CenterVertically) {
                            Text(f.substringAfterLast('\\').substringAfterLast('/'), Modifier.weight(1f), style = MaterialTheme.typography.bodySmall)
                            TextButton(onClick = { state.addVideoToTimeline(f); onClose() }) { Text("タイムラインに追加") }
                            TextButton(onClick = { state.platform.reveal(f) }) { Text("開く") }
                        }
                    }
                }
            }
        },
        confirmButton = {
            when {
                !st.recording -> Button(onClick = { state.recordOptions = o; state.startRecording() }, shapes = ButtonDefaults.shapes()) {
                    Icon(Icons.Filled.FiberManualRecord, null); Spacer(Modifier.width(6.dp)); Text(if (o.replay) "リプレイ記録を開始" else "録画開始")
                }
                st.replay -> Row {
                    FilledTonalButton(onClick = { state.saveReplay() }) { Text("今のリプレイを保存") }
                    Spacer(Modifier.width(8.dp))
                    Button(onClick = { state.stopRecording() }) { Text("停止") }
                }
                else -> Button(onClick = { state.stopRecording() }, shapes = ButtonDefaults.shapes()) { Icon(Icons.Filled.Stop, null); Spacer(Modifier.width(6.dp)); Text("停止して保存") }
            }
        },
        dismissButton = { TextButton(onClick = onClose) { Text("閉じる") } },
    )
}

/** Shown when a project references files that no longer exist. */
@Composable
fun RelinkDialog(state: AppState) {
    AlertDialog(
        onDismissRequest = { state.missingFiles = emptyList() },
        icon = { Icon(Icons.Filled.LinkOff, null) },
        title = { Text("見つからないファイルがあります") },
        text = {
            Column(Modifier.widthIn(max = 560.dp).fillMaxWidth().heightIn(max = 420.dp).verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                Text("移動・名前変更・削除されたか、外付けドライブが外れている可能性があります。", style = MaterialTheme.typography.bodySmall)
                state.missingFiles.forEach { f ->
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text(f, Modifier.weight(1f), style = MaterialTheme.typography.bodySmall, maxLines = 2)
                        TextButton(onClick = {
                            state.launch {
                                val ext = f.substringAfterLast('.', "").lowercase()
                                state.platform.pickOpen("「${f.substringAfterLast('\\').substringAfterLast('/')}」の新しい場所", if (ext.isBlank()) emptyList() else listOf(ext))?.let { state.relink(f, it) }
                            }
                        }) { Text("場所を指定") }
                    }
                }
            }
        },
        confirmButton = {
            Button(onClick = { state.launch { state.platform.pickDirectory("ファイルを探すフォルダ")?.let { state.autoRelink(it) } } }) { Text("フォルダから自動で探す") }
        },
        dismissButton = {
            Row {
                TextButton(onClick = { state.autoRelink() }) { Text("プロジェクトの近くを探す") }
                TextButton(onClick = { state.missingFiles = emptyList() }) { Text("あとで") }
            }
        },
    )
}


/** Live preview of the built-in character while editing (rendered by the core). */
@Composable
private fun BuiltinPreview(state: AppState, c: Character) {
    var img by remember { mutableStateOf<androidx.compose.ui.graphics.ImageBitmap?>(null) }
    var expr by remember { mutableStateOf(Expression.Normal) }
    val path = remember { state.platform.dataDir().trimEnd('/', '\\') + "/character_preview.png" }
    LaunchedEffect(c.appearance, expr) {
        kotlinx.coroutines.delay(120)
        runCatching {
            state.core.call("character_preview", mapOf("character" to enc(c), "expression" to str(enc(expr).jsonPrimitive.content), "path" to str(path), "w" to num(280), "h" to num(350)))
            img = state.platform.loadImage(path)
        }
    }
    Row(verticalAlignment = Alignment.CenterVertically) {
        androidx.compose.foundation.layout.Box(Modifier.size(140.dp, 175.dp), contentAlignment = Alignment.Center) {
            img?.let { androidx.compose.foundation.Image(it, "プレビュー", Modifier.fillMaxSize()) }
        }
        Column(Modifier.padding(start = 8.dp)) {
            Text("表情を試す", style = MaterialTheme.typography.labelMedium)
            Expression.entries.chunked(3).forEach { row ->
                Row(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                    row.forEach { e -> FilterChip(selected = expr == e, onClick = { expr = e }, label = { Text(e.label) }) }
                }
            }
        }
    }
}
