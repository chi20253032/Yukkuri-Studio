package studio.yukkuri.data

import kotlinx.serialization.KSerializer
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.builtins.ListSerializer
import kotlinx.serialization.builtins.serializer
import kotlinx.serialization.descriptors.SerialDescriptor
import kotlinx.serialization.encoding.Decoder
import kotlinx.serialization.encoding.Encoder
import kotlinx.serialization.json.Json

// Mirrors core/yukkuri-core/src/model.rs (serde JSON). Keep in sync.

val YkJson = Json {
    ignoreUnknownKeys = true
    encodeDefaults = true
    classDiscriminator = "type"
    explicitNulls = true
}

@Serializable(with = RgbaSerializer::class)
data class Rgba(val r: Int, val g: Int, val b: Int, val a: Int = 255) {
    fun hex(): String = "#" + listOf(r, g, b).joinToString("") { it.toString(16).padStart(2, '0') }

    companion object {
        fun parse(s: String): Rgba? {
            val h = s.trim().removePrefix("#")
            return try {
                when (h.length) {
                    6 -> Rgba(h.substring(0, 2).toInt(16), h.substring(2, 4).toInt(16), h.substring(4, 6).toInt(16))
                    8 -> Rgba(h.substring(0, 2).toInt(16), h.substring(2, 4).toInt(16), h.substring(4, 6).toInt(16), h.substring(6, 8).toInt(16))
                    else -> null
                }
            } catch (e: NumberFormatException) {
                null
            }
        }
    }
}

object RgbaSerializer : KSerializer<Rgba> {
    private val delegate = ListSerializer(Int.serializer())
    override val descriptor: SerialDescriptor = delegate.descriptor
    override fun serialize(encoder: Encoder, value: Rgba) = delegate.serialize(encoder, listOf(value.r, value.g, value.b, value.a))
    override fun deserialize(decoder: Decoder): Rgba {
        val l = delegate.deserialize(decoder)
        return Rgba(l[0], l[1], l[2], l.getOrElse(3) { 255 })
    }
}

@Serializable
sealed class Background {
    @Serializable @SerialName("color")
    data class Color(val color: Rgba) : Background()

    @Serializable @SerialName("gradient")
    data class Gradient(val top: Rgba, val bottom: Rgba) : Background()

    @Serializable @SerialName("image")
    data class Image(val path: String) : Background()
}

@Serializable
data class SubtitleStyle(
    val size: Float = 0.055f,
    @SerialName("box_color") val boxColor: Rgba = Rgba(0, 0, 0, 150),
    @SerialName("outline_width") val outlineWidth: Float = 0.006f,
    @SerialName("max_chars") val maxChars: Int = 26,
    val karaoke: Boolean = false,
    @SerialName("box_style") val boxStyle: String = "rounded",
    @SerialName("outline2_color") val outline2Color: Rgba = Rgba(255, 255, 255),
    @SerialName("outline2_width") val outline2Width: Float = 0f,
    val shadow: Float = 0f,
    @SerialName("line_spacing") val lineSpacing: Float = 1.25f,
    val ruby: Boolean = false,
    val bottom: Float = 0.03f,
    val font: String? = null,
    @SerialName("show_name") val showName: Boolean = true,
    val anim: TextAnim = TextAnim.None,
) {
    companion object {
        /** Mirrors SubtitleStyle::preset in Rust. */
        fun preset(name: String): SubtitleStyle {
            val d = SubtitleStyle()
            return when (name) {
                "yukkuri" -> d.copy(boxStyle = "none", outlineWidth = 0.007f, outline2Width = 0.004f, outline2Color = Rgba(255, 255, 255), shadow = 0.004f)
                "band" -> d.copy(boxStyle = "band", boxColor = Rgba(10, 10, 20, 190))
                "news" -> d.copy(boxStyle = "band", boxColor = Rgba(20, 40, 120, 220), outlineWidth = 0.004f, size = 0.05f)
                "minimal" -> d.copy(boxStyle = "none", outlineWidth = 0.005f, shadow = 0.003f)
                else -> d
            }
        }
        val presets = listOf("standard" to "標準（角丸ボックス）", "yukkuri" to "ゆっくり風（二重縁・影）", "band" to "帯", "news" to "ニュース風", "minimal" to "シンプル（縁取りのみ）")
    }
}

@Serializable
data class VideoSettings(
    val width: Int = 1920,
    val height: Int = 1080,
    val fps: Int = 60,
    val background: Background = Background.Gradient(Rgba(40, 60, 120), Rgba(12, 16, 40)),
    @SerialName("line_gap") val lineGap: Double = 0.25,
    @SerialName("target_lufs") val targetLufs: Double = -14.0,
    val ducking: Double = 0.6,
    val subtitle: SubtitleStyle = SubtitleStyle(),
    /** Fixed video length (null = ends with the last element). */
    @SerialName("end_lock") val endLock: Double? = null,
    /** The speaking character steps forward. */
    @SerialName("speaker_focus") val speakerFocus: Boolean = false,
    /** Characters walk on / off instead of popping. */
    @SerialName("stage_motion") val stageMotion: Boolean = true,
)

@Serializable
enum class TextAnim(val label: String) {
    @SerialName("none") None("なし"),
    @SerialName("typewriter") Typewriter("1文字ずつ"),
    @SerialName("bounce") Bounce("弾む"),
    @SerialName("wave") Wave("波打つ"),
    @SerialName("glow") Glow("光る"),
}

@Serializable
enum class Eyes(val label: String) {
    @SerialName("round") Round("ふつう"),
    @SerialName("big") Big("ぱっちり"),
    @SerialName("sharp") Sharp("つり目"),
    @SerialName("sleepy") Sleepy("眠そう"),
    @SerialName("star") Star("キラキラ"),
}

@Serializable
enum class Accessory(val label: String) {
    @SerialName("none") None("なし"),
    @SerialName("glasses") Glasses("メガネ"),
    @SerialName("sunglasses") Sunglasses("サングラス"),
    @SerialName("hairpin") Hairpin("ヘアピン"),
    @SerialName("headphones") Headphones("ヘッドホン"),
    @SerialName("scarf") Scarf("マフラー"),
}

@Serializable
enum class ShapeKind(val label: String) {
    @SerialName("arrow") Arrow("矢印"),
    @SerialName("bubble") Bubble("吹き出し"),
    @SerialName("frame") Frame("枠"),
    @SerialName("circle") Circle("丸"),
    @SerialName("table") Table("表"),
    @SerialName("bar_chart") BarChart("棒グラフ"),
    @SerialName("countdown") Countdown("カウントダウン"),
}

@Serializable
data class Chroma(val color: Rgba = Rgba(0, 255, 0), val tolerance: Float = 0.35f)

/** Accent of one mora: pitch in semitones added to the automatic one, length multiplier. */
@Serializable
data class MoraTune(val pitch: Float = 0f, val len: Float = 1f)

/** Optional settings of any item (mirrors Extra in Rust; defaults mean "unused"). */
@Serializable
data class Extra(
    val group: String? = null,
    val color: Rgba? = null,
    @SerialName("fade_in") val fadeIn: Float = 0f,
    @SerialName("fade_out") val fadeOut: Float = 0f,
    @SerialName("volume_to") val volumeTo: Float? = null,
    val echo: Float = 0f,
    val phone: Float = 0f,
    val denoise: Float = 0f,
    val trim: Double = 0.0,
    val limit: Boolean = false,
    val crop: List<Float> = listOf(0f, 0f, 0f, 0f),
    val chroma: Chroma? = null,
    @SerialName("text_anim") val textAnim: TextAnim = TextAnim.None,
    val tune: List<MoraTune> = emptyList(),
)

@Serializable
data class Marker(val id: String, val t: Double, val text: String = "", val color: Rgba = Rgba(255, 180, 0))

@Serializable
data class Track(
    val layer: Int,
    val name: String = "",
    val locked: Boolean = false,
    val hidden: Boolean = false,
    val muted: Boolean = false,
    val solo: Boolean = false,
)

@Serializable
enum class VoiceEngineKind {
    @SerialName("bouyomi") Bouyomi,
    @SerialName("voicevox") Voicevox,
    @SerialName("builtin") Builtin;

    val label: String
        get() = when (this) {
            Bouyomi -> "ゆっくり (棒読みちゃん)"
            Voicevox -> "VOICEVOX"
            Builtin -> "内蔵音声"
        }
}

@Serializable
data class VoiceSpec(
    val engine: VoiceEngineKind = VoiceEngineKind.Bouyomi,
    val voice: String = "f1",
    val speed: Int = 100,
    val pitch: Int = 100,
    val volume: Int = 100,
    /** How strongly the expression colours the voice (0..1). */
    val emotion: Float = 0f,
)

@Serializable
enum class Side {
    @SerialName("left") Left,
    @SerialName("right") Right,
    @SerialName("center") Center,
    @SerialName("hidden") Hidden,
}

@Serializable
enum class BodyType(val label: String) {
    @SerialName("manju") Manju("ゆっくり（頭だけ）"),
    @SerialName("chibi") Chibi("ちびキャラ"),
    @SerialName("tall") Tall("2頭身"),
}

@Serializable
enum class HairStyle(val label: String) {
    @SerialName("bob") Bob("ボブ"),
    @SerialName("long") LongHair("ロング"),
    @SerialName("twintail") Twintail("ツインテール"),
    @SerialName("ponytail") Ponytail("ポニーテール"),
    @SerialName("short") Short("ショート"),
}

@Serializable
enum class Hat(val label: String) {
    @SerialName("ribbon") Ribbon("リボン"),
    @SerialName("witch") Witch("魔女帽子"),
    @SerialName("cat_ears") CatEars("ネコ耳"),
    @SerialName("headband") Headband("カチューシャ"),
    @SerialName("none") None("なし"),
}

/** Voices of the built-in synthesizer (id → label). */
val BUILTIN_VOICES = listOf("yukkuri" to "ゆっくり", "female" to "女性", "male" to "男性", "child" to "子供", "robot" to "ロボット")

@Serializable
sealed class Appearance {
    @Serializable @SerialName("builtin")
    data class Builtin(
        val hair: Rgba,
        val accent: Rgba,
        val skin: Rgba,
        val body: BodyType = BodyType.Manju,
        val hairstyle: HairStyle = HairStyle.Bob,
        val hat: Hat = Hat.Ribbon,
        val clothes: Rgba? = null,
        val eyes: Eyes = Eyes.Round,
        val accessory: Accessory = Accessory.None,
    ) : Appearance()

    @Serializable @SerialName("images")
    data class Images(val dir: String) : Appearance()

    /** YMM4 / kitsune-style parts folder (後 体 顔 髪 眉 目 口 他). */
    @Serializable @SerialName("parts")
    data class Parts(val dir: String) : Appearance()
}

@Serializable
data class Character(
    val id: String,
    val name: String,
    val voice: VoiceSpec = VoiceSpec(),
    val appearance: Appearance = Appearance.Builtin(Rgba(70, 40, 30), Rgba(220, 30, 50), Rgba(255, 228, 205)),
    val side: Side = Side.Right,
    val color: Rgba = Rgba(255, 255, 255),
    val outline: Rgba = Rgba(200, 20, 40),
    val scale: Float = 0.42f,
    val flip: Boolean = false,
)

@Serializable
enum class Expression(val label: String) {
    @SerialName("normal") Normal("通常"),
    @SerialName("happy") Happy("笑顔"),
    @SerialName("angry") Angry("怒り"),
    @SerialName("sad") Sad("悲しみ"),
    @SerialName("surprised") Surprised("驚き"),
    @SerialName("smug") Smug("ドヤ顔");

    val key: String get() = name.lowercase()
}

@Serializable
enum class Anim(val label: String) {
    @SerialName("none") None("なし"),
    @SerialName("fade") Fade("フェード"),
    @SerialName("pop") Pop("ポップ"),
    @SerialName("slide_left") SlideLeft("左から"),
    @SerialName("slide_right") SlideRight("右から"),
    @SerialName("slide_up") SlideUp("下から"),
    @SerialName("shake") Shake("揺れ"),
    @SerialName("wipe") Wipe("ワイプ"),
    @SerialName("circle") Circle("円形"),
    @SerialName("zoom") Zoom("ズーム"),
    @SerialName("mosaic") Mosaic("モザイク"),
    @SerialName("page") Page("ページめくり");

    companion object {
        /** The scene transitions blend two pictures; single items can't use them. */
        val forItems = entries.filter { it < Wipe }
    }
}

@Serializable
data class TelopStyle(
    val color: Rgba = Rgba(255, 240, 80),
    val outline: Rgba = Rgba(30, 20, 0),
    val size: Float = 0.08f,
    val x: Float = 0.5f,
    val y: Float = 0.18f,
)

@Serializable
sealed class ItemKind {
    @Serializable @SerialName("line")
    data class Line(
        val character: String,
        val text: String,
        val reading: String? = null,
        val expression: Expression = Expression.Normal,
        val speed: Int? = null,
        val pitch: Int? = null,
        val volume: Int? = null,
        val emphasis: List<String> = emptyList(),
    ) : ItemKind()

    @Serializable @SerialName("telop")
    data class Telop(val text: String, val style: TelopStyle = TelopStyle()) : ItemKind()

    @Serializable @SerialName("image")
    data class Image(val path: String, val x: Float = 0.5f, val y: Float = 0.42f, val scale: Float = 0.5f) : ItemKind()

    @Serializable @SerialName("background")
    data class Bg(val background: Background) : ItemKind()

    @Serializable @SerialName("bgm")
    data class Bgm(val path: String, val volume: Float = 0.3f) : ItemKind()

    @Serializable @SerialName("se")
    data class Se(val path: String, val volume: Float = 1f) : ItemKind()

    @Serializable @SerialName("scene")
    data class Scene(val title: String, val transition: Anim = Anim.Fade) : ItemKind()

    @Serializable @SerialName("video")
    data class Video(
        val path: String,
        val x: Float = 0.5f,
        val y: Float = 0.42f,
        val scale: Float = 0.6f,
        val trim: Double = 0.0,
        val speed: Float = 1f,
        val volume: Float = 1f,
    ) : ItemKind()

    @Serializable @SerialName("visibility")
    data class Visibility(val character: String, val visible: Boolean) : ItemKind()

    @Serializable @SerialName("effect")
    data class Effect(val effect: EffectKind, val strength: Float = 0.5f) : ItemKind()

    @Serializable @SerialName("shape")
    data class Shape(
        val shape: ShapeKind = ShapeKind.Arrow,
        val x: Float = 0.5f,
        val y: Float = 0.4f,
        val w: Float = 0.3f,
        val h: Float = 0.25f,
        val color: Rgba = Rgba(230, 40, 60),
        val fill: Rgba = Rgba(255, 255, 255, 235),
        val text: String = "",
    ) : ItemKind()
}

@Serializable
enum class EffectKind(val label: String) {
    @SerialName("shake") Shake("揺れ"),
    @SerialName("zoom") Zoom("ズーム"),
    @SerialName("focus_lines") FocusLines("集中線"),
    @SerialName("flash") Flash("フラッシュ"),
    @SerialName("blur") Blur("ぼかし"),
    @SerialName("grayscale") Grayscale("モノクロ"),
    @SerialName("sepia") Sepia("セピア"),
    @SerialName("warm") Warm("暖色"),
    @SerialName("cool") Cool("寒色"),
    @SerialName("vignette") Vignette("周辺減光"),
    @SerialName("glitch") Glitch("グリッチ"),
    @SerialName("rain") Rain("雨"),
    @SerialName("snow") Snow("雪"),
    @SerialName("confetti") Confetti("紙吹雪"),
    @SerialName("sparkle") Sparkle("キラキラ"),
    @SerialName("old_film") OldFilm("古い映画"),
}

@Serializable
enum class Ease(val label: String) {
    @SerialName("linear") Linear("一定"),
    @SerialName("ease_in") EaseIn("加速"),
    @SerialName("ease_out") EaseOut("減速"),
    @SerialName("ease_in_out") EaseInOut("なめらか"),
    @SerialName("back") Back("はずむ"),
    @SerialName("bounce") Bounce("バウンド"),
    @SerialName("step") Step("瞬間"),
}

@Serializable
data class Keyframe(
    val t: Double,
    val x: Float,
    val y: Float,
    val scale: Float = 1f,
    val rotation: Float = 0f,
    val opacity: Float = 1f,
    val ease: Ease = Ease.Linear,
)

@Serializable
data class Item(
    val id: String,
    val layer: Int,
    val start: Double,
    val duration: Double,
    @SerialName("anim_in") val animIn: Anim = Anim.None,
    @SerialName("anim_out") val animOut: Anim = Anim.None,
    val kind: ItemKind,
    val keyframes: List<Keyframe> = emptyList(),
    val extra: Extra = Extra(),
) {
    val end: Double get() = start + duration
    /** Images, videos and telops can be moved in the preview and keyframed. */
    val isVisual: Boolean get() = kind is ItemKind.Image || kind is ItemKind.Video || kind is ItemKind.Telop || kind is ItemKind.Shape
    val hasSound: Boolean get() = kind is ItemKind.Line || kind is ItemKind.Bgm || kind is ItemKind.Se || kind is ItemKind.Video
}

object Layers {
    const val BACKGROUND = 0
    const val IMAGE = 1
    const val LINE = 2
    const val TELOP = 3
    const val SCENE = 4
    const val BGM = 5
    const val SE = 6
    const val VIDEO = 7
    const val EFFECT = 8
    const val SHAPE = 9
    val names = listOf("背景", "画像", "セリフ", "テロップ", "シーン", "BGM", "効果音", "動画", "エフェクト", "図形")
}

@Serializable
data class Project(
    @SerialName("format_version") val formatVersion: Int = 2,
    val id: String,
    val name: String,
    val settings: VideoSettings = VideoSettings(),
    val characters: List<Character> = emptyList(),
    val items: List<Item> = emptyList(),
    @SerialName("ai_history") val aiHistory: List<ChatMessage> = emptyList(),
    val thumbnail: ThumbSpec? = null,
    val markers: List<Marker> = emptyList(),
    val tracks: List<Track> = emptyList(),
) {
    fun track(layer: Int): Track = tracks.firstOrNull { it.layer == layer } ?: Track(layer)
    /** [ids] plus everything grouped with them. */
    fun withGroups(ids: Collection<String>): List<String> {
        val groups = items.filter { it.id in ids }.mapNotNull { it.extra.group }.toSet()
        return items.filter { it.id in ids || it.extra.group in groups }.map { it.id }
    }

    fun character(id: String) = characters.firstOrNull { it.id == id }

    /** Same rule as Project::character_visible in Rust. */
    fun characterVisible(id: String, t: Double): Boolean {
        var visible = character(id)?.side != Side.Hidden
        var best = Double.NEGATIVE_INFINITY
        for (it in items) {
            val k = it.kind
            if (k is ItemKind.Visibility && k.character == id && it.start <= t && it.start >= best) {
                best = it.start
                visible = k.visible
            }
        }
        return visible
    }
    val lines: List<Item> get() = items.filter { it.kind is ItemKind.Line }.sortedBy { it.start }
    /** Same rule as Project::duration in Rust (fixed length never cuts speech). */
    val duration: Double
        get() {
            val content = items.filter { it.kind !is ItemKind.Bgm && it.kind !is ItemKind.Bg && it.kind !is ItemKind.Visibility }.maxOfOrNull { it.end } ?: 0.0
            val lock = settings.endLock ?: return content
            return maxOf(lock, items.filter { it.kind is ItemKind.Line }.maxOfOrNull { it.end } ?: 0.0)
        }

    /** Times an edited element snaps to (mirrors Project::snap_points). */
    fun snapPoints(exclude: Set<String>): List<Double> {
        val v = mutableListOf(0.0, duration)
        for (it in items) {
            if (it.id in exclude) continue
            v += it.start
            if (it.kind !is ItemKind.Visibility && it.kind !is ItemKind.Scene) v += it.end
        }
        v += markers.map { it.t }
        return v.sorted()
    }
}

@Serializable
data class ThumbSpec(
    val t: Double = 0.0,
    val title: String = "",
    val sub: String = "",
    @SerialName("title_color") val titleColor: Rgba = Rgba(255, 236, 60),
    val outline: Rgba = Rgba(20, 10, 0),
    @SerialName("sub_band") val subBand: Rgba = Rgba(220, 30, 60, 235),
    val layout: String = "left",
    val characters: List<String> = emptyList(),
    val expression: Expression = Expression.Surprised,
    val darken: Float = 0.35f,
    val tilt: Float = -4f,
)

@Serializable
data class ItemBox(val id: String, val kind: String, val cx: Float, val cy: Float, val w: Float, val h: Float, val rotation: Float = 0f)

@Serializable
data class Asset(val path: String, val name: String, val kind: String, val tags: List<String> = emptyList(), val size: Long = 0)

@Serializable
data class ExportJob(
    val id: String,
    val name: String,
    val path: String,
    val vertical: Boolean = false,
    val status: String,
    val done: Long = 0,
    val total: Long = 0,
    val error: String? = null,
)

@Serializable
data class AutosaveEntry(val file: String, val name: String, val modified: Long = 0, val duration: Double = 0.0, val lines: Int = 0, val id: String = "")

@Serializable
data class UpdateInfo(val current: String, val latest: String, val available: Boolean, val notes: String = "", val url: String = "", val asset: String? = null)

@Serializable
data class EngineConfig(
    @SerialName("bouyomi_dir") val bouyomiDir: String = "",
    @SerialName("bouyomi_addr") val bouyomiAddr: String = "127.0.0.1:50801",
    @SerialName("voicevox_url") val voicevoxUrl: String = "http://127.0.0.1:50021",
    @SerialName("fallback_builtin") val fallbackBuiltin: Boolean = true,
    @SerialName("bouyomi_autostart") val bouyomiAutostart: Boolean = true,
)

@Serializable
data class GpuInfo(
    val available: Boolean = false,
    val name: String = "",
    val backend: String = "",
    val hardware: Boolean = false,
    val enabled: Boolean = false,
)

@Serializable
data class RecordOptions(
    val source: String = "screen",
    val monitor: Int = 0,
    val window: String = "",
    val fps: Int = 60,
    val quality: Int = 20,
    @SerialName("system_audio") val systemAudio: Boolean = true,
    val microphone: Boolean = false,
    @SerialName("out_dir") val outDir: String = "",
    val replay: Boolean = false,
    @SerialName("replay_seconds") val replaySeconds: Int = 60,
)

@Serializable
data class RecordStatus(
    val recording: Boolean = false,
    val replay: Boolean = false,
    val seconds: Double = 0.0,
    @SerialName("last_file") val lastFile: String? = null,
    val error: String? = null,
    val encoder: String = "",
    val capture: String = "",
)

@Serializable
data class AiConfig(
    @SerialName("api_key") val apiKey: String = "",
    val model: String = "claude-opus-5-6",
    val endpoint: String = "https://api.anthropic.com/v1/messages",
    val effort: String = "high",
)

@Serializable
data class RecentEntry(
    val path: String,
    val name: String,
    val modified: Long = 0,
    val duration: Double = 0.0,
    val thumbnail: String? = null,
)

@Serializable
data class AppConfig(
    val engines: EngineConfig = EngineConfig(),
    val ai: AiConfig = AiConfig(),
    @SerialName("user_dict") val userDict: Map<String, String> = emptyMap(),
    val recent: List<RecentEntry> = emptyList(),
    val theme: String = "system",
    @SerialName("autosave_seconds") val autosaveSeconds: Int = 60,
    @SerialName("default_encoder") val defaultEncoder: String = "auto",
    @SerialName("subtitle_templates") val subtitleTemplates: Map<String, SubtitleStyle> = emptyMap(),
    @SerialName("library_dirs") val libraryDirs: List<String> = emptyList(),
    @SerialName("asset_tags") val assetTags: Map<String, List<String>> = emptyMap(),
    val shortcuts: Map<String, String> = emptyMap(),
    @SerialName("guide_done") val guideDone: Boolean = false,
    val ripple: Boolean = false,
    @SerialName("auto_quality") val autoQuality: Boolean = true,
)

@Serializable
data class ExportOptions(
    val path: String,
    val encoder: String = "auto",
    val crf: Int = 18,
    val width: Int? = null,
    val height: Int? = null,
    val fps: Int? = null,
    @SerialName("audio_bitrate_k") val audioBitrateK: Int = 320,
    @SerialName("normalize_loudness") val normalizeLoudness: Boolean = true,
    @SerialName("write_srt") val writeSrt: Boolean = true,
    @SerialName("write_chapters") val writeChapters: Boolean = true,
    val vertical: Boolean = false,
    val start: Double? = null,
    val end: Double? = null,
    /** "" (video) | "gif" | "audio" */
    val format: String = "",
)

@Serializable
data class ExportStatus(
    val running: Boolean = false,
    val done: Long = 0,
    val total: Long = 0,
    val error: String? = null,
    @SerialName("finished_path") val finishedPath: String? = null,
)

@Serializable
data class ChatMessage(val role: String, val content: String)

@Serializable
data class AiResult(
    val explanation: String,
    val script: String? = null,
    val attempts: Int = 1,
    val errors: List<String> = emptyList(),
    val diff: List<List<String>> = emptyList(),
    val outline: String? = null,
    val hunks: List<Hunk> = emptyList(),
)

/** One change of an AI edit that can be accepted on its own. */
@Serializable
data class Hunk(val line: Int, val removed: List<String> = emptyList(), val added: List<String> = emptyList(), val reason: String = "")

@Serializable
data class AiVariant(
    val title: String,
    val reason: String = "",
    val script: String,
    val hunks: List<Hunk> = emptyList(),
    val diff: List<List<String>> = emptyList(),
    val lines: List<List<String>> = emptyList(),
)

@Serializable
data class AiProgress(val running: Boolean = false, val phase: String = "", val chars: Int = 0, val tail: String = "")

/** A result of the script check, the export check or the AI review. */
@Serializable
data class Finding(val level: String, val message: String, val suggestion: String = "", val t: Double = 0.0, val id: String? = null)

@Serializable
data class ProjectTemplate(val id: String, val name: String, val about: String = "", val user: Boolean = false)

@Serializable
data class BuiltinSound(val path: String, val name: String, val use: String = "")

@Serializable
data class ImportedLine(val character: String, val text: String, val expression: Expression = Expression.Normal)

@Serializable
data class Mora(val kana: String, val pause: Boolean = false, val pitch: Float = 0f)


@Serializable
data class AiOptions(
    @SerialName("only_lines") val onlyLines: List<Int> = emptyList(),
    val staged: Boolean = false,
    val polish: Boolean = false,
)

fun formatTime(t: Double): String {
    val total = t.coerceAtLeast(0.0)
    val cs = (total * 100).toLong()
    val m = cs / 6000
    val s = (cs / 100) % 60
    val f = cs % 100
    return "$m:" + s.toString().padStart(2, '0') + "." + f.toString().padStart(2, '0')
}
