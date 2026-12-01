package studio.yukkuri

import studio.yukkuri.data.Core
import studio.yukkuri.data.YkJson
import studio.yukkuri.data.Project
import studio.yukkuri.data.str
import java.io.File
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue

/** Calls the real Rust library through JNA (skipped when it is not built). */
class CoreIntegrationTest {
    @Test
    fun addLineThroughFfi() {
        val lib = System.getenv("YK_CORE_LIB") ?: return
        if (!File(lib).exists()) return
        val dir = kotlin.io.path.createTempDirectory("yk").toString()
        DesktopCore.init(dir)
        val core = Core(DesktopCore)
        core.callBlocking("new_project", mapOf("template" to str("explainer")))
        val r = core.callBlocking("add_line", mapOf("character" to str("reimu"), "text" to str("ゆっくりしていってね")))
        val p = YkJson.decodeFromJsonElement(Project.serializer(), r["project"]!!)
        assertEquals(1, p.lines.size)
        assertTrue(p.duration > 0.3)
        val frame = core.render(0.5, 64, 36)
        assertTrue(frame != null && frame.size == 64 * 36 * 4)
    }
}
