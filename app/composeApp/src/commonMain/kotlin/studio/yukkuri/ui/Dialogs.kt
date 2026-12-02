package studio.yukkuri.ui

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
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
    val st = state.exportStatus
    val encoderNames = mapOf(
        "libx264" to "H.264 (CPU・高画質)", "libx265" to "H.265/HEVC 10bit (CPU)", "h264_nvenc" to "H.264 NVIDIA NVENC (高速)",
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
                Row(verticalAlignment = Alignment.CenterVertically) {
                    OutlinedTextField(path, { path = it }, label = { Text("保存先") }, singleLine = true, modifier = Modifier.weight(1f))
                    IconButton(onClick = {
                        state.launch { state.platform.pickSave("書き出し先", p.name + ".mp4", if (encoder == "prores_ks") "mov" else "mp4")?.let { path = it } }
                    }) { Icon(Icons.Filled.FolderOpen, "参照") }
                }
                EnumDropdown("エンコーダー", encoder, encoders, { encoderNames[it] ?: it }, { encoder = it })
                EnumDropdown(
                    "解像度", res, listOf("project", "2160", "1440", "1080", "720"),
                    { if (it == "project") "プロジェクト (${p.settings.width}×${p.settings.height})" else "${it}p" }, { res = it },
                )
                EnumDropdown("フレームレート", fps, listOf(24, 30, 60, 120), { "$it fps" }, { fps = it })
                LabeledSlider("画質 (CRF/CQ: 小さいほど高画質)", crf, 0f..40f) { crf = it }
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Switch(loud, { loud = it }); Spacer(Modifier.width(8.dp)); Text("ラウドネス自動調整 (${p.settings.targetLufs} LUFS)")
                }
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Switch(srt, { srt = it }); Spacer(Modifier.width(8.dp)); Text("字幕(SRT)と YouTube チャプターも出力")
                }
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
                Button(onClick = {
                    val h = res.toIntOrNull()
                    val w = h?.let { (it.toLong() * p.settings.width / p.settings.height).toInt() and 1.inv() }
                    state.startExport(
                        ExportOptions(path = path, encoder = encoder, crf = crf.toInt(), width = w, height = h, fps = fps, normalizeLoudness = loud, writeSrt = srt, writeChapters = srt),
                    )
                }, enabled = path.isNotBlank(), shapes = ButtonDefaults.shapes()) { Text("書き出し開始") }
            }
        },
        dismissButton = { if (st?.running != true) TextButton(onClick = onClose) { Text("閉じる") } },
    )
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class, ExperimentalMaterial3Api::class)
@Composable
fun SettingsDialog(state: AppState, onClose: () -> Unit) {
    var c by remember { mutableStateOf(state.config) }
    var tab by remember { mutableStateOf(0) }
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
                            EnumDropdown("モデル", c.ai.model, listOf("claude-opus-5-5", "claude-sonnet-5-5", "claude-haiku-5-5", "claude-fable-5-2"), { it }, { c = c.copy(ai = c.ai.copy(model = it)) })
                            EnumDropdown("思考の深さ", c.ai.effort, listOf("low", "medium", "high", "xhigh", "max"), { it }, { c = c.copy(ai = c.ai.copy(effort = it)) })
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
                } else {
                    OutlinedTextField(c.voice.voice, { c = c.copy(voice = c.voice.copy(voice = it)) }, label = { Text("話者 ID") }, singleLine = true, modifier = Modifier.fillMaxWidth())
                }
                LabeledSlider("話速", c.voice.speed.toFloat(), 50f..300f) { c = c.copy(voice = c.voice.copy(speed = it.toInt())) }
                LabeledSlider("高さ", c.voice.pitch.toFloat(), 50f..200f) { c = c.copy(voice = c.voice.copy(pitch = it.toInt())) }
                LabeledSlider("音量", c.voice.volume.toFloat(), 0f..200f) { c = c.copy(voice = c.voice.copy(volume = it.toInt())) }
                Section("見た目")
                EnumDropdown("位置", c.side, Side.entries, { mapOf(Side.Left to "左", Side.Right to "右", Side.Center to "中央", Side.Hidden to "非表示")[it]!! }, { c = c.copy(side = it) })
                LabeledSlider("大きさ", c.scale, 0.1f..1f, { (it * 100).toInt().toString() + "%" }) { c = c.copy(scale = it) }
                ColorField("字幕の文字色", c.color) { c = c.copy(color = it) }
                ColorField("字幕の縁取り色 / テーマ色", c.outline) { c = c.copy(outline = it) }
                when (val a = c.appearance) {
                    is Appearance.Builtin -> {
                        ColorField("髪の色", a.hair) { c = c.copy(appearance = a.copy(hair = it)) }
                        ColorField("リボンの色", a.accent) { c = c.copy(appearance = a.copy(accent = it)) }
                        ColorField("肌の色", a.skin) { c = c.copy(appearance = a.copy(skin = it)) }
                        OutlinedButton(onClick = {
                            state.launch { state.platform.pickDirectory("立ち絵フォルダ（base.png, eyes_open.png, mouth_a.png …）")?.let { c = c.copy(appearance = Appearance.Images(it)) } }
                        }) { Text("立ち絵画像フォルダを使う") }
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
                    "解像度", "${s.width}x${s.height}", listOf("1920x1080", "2560x1440", "3840x2160", "1280x720", "1080x1920", "1080x1080"), { it },
                    { v -> val (w, h) = v.split('x').map(String::toInt); s = s.copy(width = w, height = h) },
                )
                EnumDropdown("フレームレート", s.fps, listOf(24, 30, 60, 120), { "$it fps" }, { s = s.copy(fps = it) })
                LabeledSlider("セリフの間隔（秒）", s.lineGap.toFloat(), 0f..2f, { ((it * 100).toInt() / 100.0).toString() }) { s = s.copy(lineGap = it.toDouble()) }
                LabeledSlider("目標ラウドネス（LUFS）", s.targetLufs.toFloat(), -24f..-9f) { s = s.copy(targetLufs = it.toDouble()) }
                LabeledSlider("BGM 自動ダッキング", s.ducking.toFloat(), 0f..1f, { (it * 100).toInt().toString() + "%" }) { s = s.copy(ducking = it.toDouble()) }
                Section("字幕")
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
