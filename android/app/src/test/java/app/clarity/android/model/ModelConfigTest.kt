package app.clarity.android.model

import com.google.firebase.ai.InferenceMode
import com.google.firebase.ai.type.JsonSchema
import com.google.firebase.ai.type.PublicPreviewAPI
import com.google.firebase.ai.type.ThinkingLevel
import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * The generation config T5.3 sends (`docs/verdict.md`, "On the cloud path") and the schema it
 * carries. The reserves come from core through the FFI in the app
 * ([ModelConfig.OutputReserves.fromCore]; their values are pinned by ffi/tests/surface.rs and
 * the FFI smoke test); here, where the core library cannot load, odd stand-in numbers show the
 * config takes each path's reserve from what it is given, and a source scan shows the model
 * code carries no reserve literal of its own.
 */
class ModelConfigTest {
    private val reserves = ModelConfig.OutputReserves(onDevice = 111, cloud = 999)

    private fun repoFile(relative: String): File {
        var dir: File? = File("").absoluteFile
        while (dir != null) {
            val f = File(dir, relative)
            if (f.exists()) return f
            dir = dir.parentFile
        }
        throw AssertionError("$relative not found above the working directory")
    }

    /** The schema block of docs/verdict.md, which core's JSON_SCHEMA equals (a core test checks). */
    private fun coreSchema(): String {
        val doc = repoFile("docs/verdict.md").readText()
        val block = doc.substringAfter("<!-- schema:start -->").substringBefore("<!-- schema:end -->").trim()
        return block.removePrefix("```json").removeSuffix("```").trim()
    }

    @Test
    fun theCloudConfigUsesTheCloudReserveJsonTheSchemaAndLowThinking() {
        val schema = VerdictSchema.fromCore(coreSchema())
        val b = ModelConfig.cloudGenerationConfig(reserves, schema).toBuilder()
        assertEquals(999, b.maxOutputTokens)
        assertEquals("application/json", b.responseMimeType)
        assertSame(schema, b.responseJsonSchema)
        val thinking = b.thinkingConfig ?: throw AssertionError("no thinking config")
        val level = thinking.javaClass.getDeclaredField("thinkingLevel").apply { isAccessible = true }.get(thinking)
        assertSame(ThinkingLevel.LOW, level)
        assertEquals(null, b.temperature)
    }

    @OptIn(PublicPreviewAPI::class)
    @Test
    fun theOnDeviceConfigUsesTheOnDeviceReserveAndPrefersTheDevice() {
        val c = ModelConfig.onDeviceConfig(reserves)
        assertEquals(111, c.maxOutputTokens)
        assertSame(InferenceMode.PREFER_ON_DEVICE, c.mode)
        assertSame(InferenceMode.PREFER_ON_DEVICE, ModelConfig.MODE)
        assertEquals("PREFER_ON_DEVICE", ModelConfig.MODE_NAME)
    }

    @Test
    fun theModelCodeCarriesNoReserveLiteral() {
        val dir = repoFile("android/app/src/main/java/app/clarity/android/model")
        val files = dir.listFiles { f -> f.name.endsWith(".kt") }.orEmpty()
        assertTrue(files.isNotEmpty())
        val literal = Regex("""\b(256|2048|2_048)\b""")
        for (f in files) {
            assertTrue("${f.name} carries a reserve literal", literal.find(f.readText()) == null)
        }
    }

    @Test
    fun theCloudSchemaIsCoresSchemaInTheSdksTerms() {
        val s = VerdictSchema.fromCore(coreSchema())
        assertEquals("OBJECT", s.type.uppercase())
        assertEquals("ModelVerdict", s.title)
        val props = s.properties ?: throw AssertionError("no properties")
        assertEquals(setOf("verdict", "family", "reason", "lang"), props.keys)
        assertEquals(setOf("verdict", "family", "reason", "lang"), s.required.orEmpty().toSet())
        assertEquals(listOf("FAKE", "ASK", "REAL"), props.getValue("verdict").enum)
        assertEquals(listOf("en", "hi", "ml"), props.getValue("lang").enum)
        for (name in listOf("family", "reason")) {
            val p: JsonSchema<*> = props.getValue(name)
            assertEquals("STRING", p.type.uppercase())
            assertEquals(null, p.enum)
        }
    }

    @Test
    fun aSchemaTheSdkCannotCarryIsRefused() {
        val nested = """{"type":"object","properties":{"x":{"type":"object","properties":{}}},"required":["x"]}"""
        val undeclared = """{"type":"object","properties":{"x":{"type":"string"}},"required":["y"]}"""
        for (bad in listOf(nested, undeclared, """{"type":"array"}""")) {
            val refused = runCatching { VerdictSchema.fromCore(bad) }.exceptionOrNull()
            assertTrue(bad, refused is IllegalArgumentException)
        }
    }

    @Test
    fun theCloudPriceIsHydrogensListPrice() {
        // US$1.50 in and US$7.50 out per 1M tokens (T3.2a); thinking billed as output.
        assertEquals(0.0015 + 0.0015, TokenUsage(prompt = 1000, output = 50, thoughts = 150).cloudCostUsd(), 1e-12)
    }
}
