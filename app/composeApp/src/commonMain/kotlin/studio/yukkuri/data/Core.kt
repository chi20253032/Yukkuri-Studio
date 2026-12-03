package studio.yukkuri.data

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.put
import kotlinx.serialization.json.encodeToJsonElement

class CoreException(message: String) : Exception(message)

/** Thin typed wrapper around the JSON command interface of the Rust core. */
class Core(private val native: NativeCore) {
    fun callBlocking(cmd: String, args: Map<String, JsonElement> = emptyMap()): JsonObject {
        val req = buildJsonObject {
            put("cmd", cmd)
            args.forEach { (k, v) -> put(k, v) }
        }
        val res = YkJson.parseToJsonElement(native.call(req.toString())).jsonObject
        if (res["ok"]?.jsonPrimitive?.booleanOrNull != true) {
            throw CoreException(res["error"]?.jsonPrimitive?.content ?: "不明なエラー")
        }
        return res
    }

    suspend fun call(cmd: String, args: Map<String, JsonElement> = emptyMap()): JsonObject =
        withContext(Dispatchers.Default) { callBlocking(cmd, args) }

    fun render(t: Double, w: Int, h: Int): ByteArray? {
        val buf = ByteArray(w * h * 4)
        return if (native.render(t, w, h, buf) == 0) buf else null
    }
}

fun str(s: String?): JsonElement = JsonPrimitive(s)
fun num(n: Number?): JsonElement = JsonPrimitive(n)
fun bool(b: Boolean): JsonElement = JsonPrimitive(b)
inline fun <reified T> enc(v: T): JsonElement = YkJson.encodeToJsonElement(v)
