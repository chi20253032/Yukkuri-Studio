package studio.yukkuri

import studio.yukkuri.data.*
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue

/** Verifies the Kotlin model decodes exactly what the Rust core emits. */
class ModelTest {
    private val rustJson = """
    {"format_version":1,"id":"p1","name":"t","settings":{"width":1920,"height":1080,"fps":60,
     "background":{"type":"gradient","top":[40,60,120,255],"bottom":[12,16,40,255]},
     "line_gap":0.25,"target_lufs":-14.0,"ducking":0.6,
     "subtitle":{"size":0.055,"box_color":[0,0,0,150],"outline_width":0.006,"max_chars":26,"karaoke":true}},
     "characters":[{"id":"reimu","name":"霊夢","voice":{"engine":"bouyomi","voice":"f1","speed":100,"pitch":100,"volume":100},
       "appearance":{"type":"builtin","hair":[70,40,30,255],"accent":[220,30,50,255],"skin":[255,228,205,255]},
       "side":"right","color":[255,255,255,255],"outline":[200,20,40,255],"scale":0.42}],
     "items":[
       {"id":"a","layer":2,"start":0.0,"duration":2.0,"anim_in":"none","anim_out":"none",
        "kind":{"type":"line","character":"reimu","text":"こんにちは","reading":null,"expression":"happy","speed":null,"pitch":null,"volume":null,"emphasis":[]}},
       {"id":"b","layer":0,"start":1.0,"duration":1.0,"anim_in":"none","anim_out":"none",
        "kind":{"type":"background","background":{"type":"color","color":[0,0,0,255]}}},
       {"id":"c","layer":4,"start":0.0,"duration":2.2,"anim_in":"none","anim_out":"none","kind":{"type":"scene","title":"導入","transition":"slide_left"}}
     ]}
    """.trimIndent()

    @Test
    fun decodesRustProject() {
        val p = YkJson.decodeFromString(Project.serializer(), rustJson)
        assertEquals(3, p.items.size)
        val line = p.items[0].kind as ItemKind.Line
        assertEquals(Expression.Happy, line.expression)
        assertTrue(p.items[1].kind is ItemKind.Bg)
        assertEquals(Anim.SlideLeft, (p.items[2].kind as ItemKind.Scene).transition)
        assertEquals(2.2, p.duration)
        // round trip
        val again = YkJson.decodeFromString(Project.serializer(), YkJson.encodeToString(Project.serializer(), p))
        assertEquals(p, again)
    }

    @Test
    fun formatsTime() {
        assertEquals("1:05.50", formatTime(65.5))
        assertEquals("#ff0080", Rgba(255, 0, 128).hex())
        assertEquals("今日は量子だぜ", studio.yukkuri.ui.displayText("今日は{量子|りょうし}だぜ"))
        assertEquals("{壊れた", studio.yukkuri.ui.displayText("{壊れた"))
    }
}
