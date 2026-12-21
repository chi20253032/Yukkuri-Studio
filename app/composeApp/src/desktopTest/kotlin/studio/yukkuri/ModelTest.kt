package studio.yukkuri

import studio.yukkuri.ui.editorCommands
import studio.yukkuri.ui.prettyShortcut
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

    @Test
    fun v2EffectsKeyframesAndSnapping() {
        val json = """
        {"format_version":1,"id":"p2","name":"v2","settings":{"width":1920,"height":1080,"fps":30,"end_lock":12.0},
         "characters":[],
         "items":[
           {"id":"fx","layer":8,"start":1.0,"duration":1.5,"kind":{"type":"effect","effect":"focus_lines","strength":0.7}},
           {"id":"img","layer":1,"start":2.0,"duration":4.0,"kind":{"type":"image","path":"a.png","x":0.5,"y":0.5,"scale":0.5},
            "keyframes":[{"t":0.0,"x":0.5,"y":0.5,"scale":1.0,"rotation":0.0,"opacity":1.0,"ease":"linear"},
                         {"t":4.0,"x":0.6,"y":0.5,"scale":1.25,"rotation":0.0,"opacity":1.0,"ease":"ease_in_out"}]}
         ]}
        """.trimIndent()
        val p = YkJson.decodeFromString(Project.serializer(), json)
        val fx = p.items.first { it.id == "fx" }.kind as ItemKind.Effect
        assertEquals(EffectKind.FocusLines, fx.effect)
        val img = p.items.first { it.id == "img" }
        assertEquals(2, img.keyframes.size)
        assertEquals(Ease.EaseInOut, img.keyframes[1].ease)
        assertTrue(img.isVisual)
        // locked length wins over shorter content
        assertEquals(12.0, p.duration)
        val pts = p.snapPoints(setOf("img"))
        assertTrue(0.0 in pts && 12.0 in pts && 1.0 in pts && 2.5 in pts)
        assertTrue(2.0 !in pts)
        // round trip keeps keyframes
        val again = YkJson.decodeFromString(Project.serializer(), YkJson.encodeToString(Project.serializer(), p))
        assertEquals(p, again)
    }

    @Test
    fun builtinLookDecodesWithAndWithoutNewFields() {
        val old = YkJson.decodeFromString(Appearance.serializer(), """{"type":"builtin","hair":[1,2,3,255],"accent":[4,5,6,255],"skin":[7,8,9,255]}""")
        assertEquals(BodyType.Manju, (old as Appearance.Builtin).body)
        val new = YkJson.decodeFromString(Appearance.serializer(), """{"type":"builtin","hair":[1,2,3,255],"accent":[4,5,6,255],"skin":[7,8,9,255],"body":"chibi","hairstyle":"long","hat":"cat_ears"}""") as Appearance.Builtin
        assertEquals(BodyType.Chibi, new.body)
        assertEquals(HairStyle.LongHair, new.hairstyle)
        assertEquals(Hat.CatEars, new.hat)
    }

    @Test
    fun v3FieldsSurviveARoundTrip() {
        val item = Item(
            id = "a", layer = Layers.SHAPE, start = 1.0, duration = 2.0,
            kind = ItemKind.Shape(ShapeKind.BarChart, text = "夏=80"),
            extra = Extra(fadeIn = 0.5f, echo = 0.2f, chroma = Chroma(), group = "g", color = Rgba(1, 2, 3), tune = listOf(MoraTune(2f, 1.2f))),
        )
        val json = YkJson.encodeToString(Item.serializer(), item)
        assertEquals(item, YkJson.decodeFromString(Item.serializer(), json))
    }

    @Test
    fun groupsAreSelectedTogether() {
        fun it(id: String, g: String?) = Item(id = id, layer = 0, start = 0.0, duration = 1.0, kind = ItemKind.Telop("x"), extra = Extra(group = g))
        val p = Project(id = "p", name = "p", items = listOf(it("a", "g"), it("b", "g"), it("c", null)))
        assertEquals(setOf("a", "b"), p.withGroups(listOf("a")).toSet())
        assertEquals(setOf("c"), p.withGroups(listOf("c")).toSet())
    }

    @Test
    fun everyShortcutBelongsToOneCommand() {
        val keys = editorCommands.flatMap { it.keys.split('|') }.filter { it.isNotEmpty() }
        assertEquals(keys.size, keys.toSet().size, "duplicate: ${keys.groupBy { it }.filter { it.value.size > 1 }.keys}")
        assertEquals(editorCommands.size, editorCommands.map { it.id }.toSet().size)
        assertEquals("Ctrl+← / +", prettyShortcut("Ctrl+Left|+"))
    }
}
