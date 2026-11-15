package app.clarity.android.model

import java.io.File
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonObject
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * The on-device structured output (T5.3b): the shape ML Kit is given is core's schema, and the
 * decoded object reaches core re-serialised field for field, never repaired. Core's own parse
 * of that text is pinned in core (`model_verdict::parse`); here the text is checked to be the
 * bare object in core's field order, with nothing added, dropped or fixed.
 */
class DeviceVerdictTest {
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

    private fun decoded(verdict: String?, family: String?, reason: String?, lang: String?) =
        DeviceVerdict_MlKitCompanion().apply {
            this.verdict = verdict
            this.family = family
            this.reason = reason
            this.lang = lang
        }

    @Test
    fun theDecodedObjectIsReserialisedAsTheBareObjectInCoresFieldOrder() {
        val json = DeviceVerdict.answerJson(decoded("FAKE", "none", "Asks for an OTP to unblock an account.", "en"))
        assertEquals("""{"verdict":"FAKE","family":"none","reason":"Asks for an OTP to unblock an account.","lang":"en"}""", json)
    }

    @Test
    fun valuesAreCarriedAsDecodedNeverRepaired() {
        // A wrong-case verdict, an unknown family, a two-line reason and a quote all go to core as
        // they are, escaped as JSON, so core rejects or accepts them exactly as it would the text.
        val json = DeviceVerdict.answerJson(decoded("real", "Some Family", "line one\nline \"two\"", "EN"))!!
        val back = Json.parseToJsonElement(json).jsonObject
        assertEquals(listOf("verdict", "family", "reason", "lang"), back.keys.toList())
        assertEquals("\"real\"", back.getValue("verdict").toString())
        assertEquals("\"Some Family\"", back.getValue("family").toString())
        assertEquals("\"line one\\nline \\\"two\\\"\"", back.getValue("reason").toString())
        assertEquals("\"EN\"", back.getValue("lang").toString())
    }

    @Test
    fun anUnsetFieldIsWrittenAsNullWhichCoreRejects() {
        val json = DeviceVerdict.answerJson(decoded("ASK", null, "A reason.", "en"))
        assertEquals("""{"verdict":"ASK","family":null,"reason":"A reason.","lang":"en"}""", json)
    }

    @Test
    fun anythingButTheDeviceObjectIsNoAnswer() {
        assertNull(DeviceVerdict.answerJson(null))
        assertNull(DeviceVerdict.answerJson("""{"verdict":"REAL"}"""))
    }

    @Test
    fun theDeviceShapeIsCoresSchemaWithNothingAdded() {
        val detail = DeviceVerdict.detail(coreSchema())
        assertEquals("ModelVerdict", detail.description)
        assertEquals(listOf("verdict", "family", "reason", "lang"), detail.guideDetails.map { it.name })
        for (g in detail.guideDetails) {
            assertEquals(String::class, g.type)
            assertFalse(g.name, g.nullable)
            assertFalse(g.name, g.isList)
            assertEquals(g.name, "", g.description)
            assertNull(g.name, g.pattern)
        }
        val byName = detail.guideDetails.associateBy { it.name }
        assertArrayEquals(arrayOf("FAKE", "ASK", "REAL"), byName.getValue("verdict").enumValues)
        assertArrayEquals(arrayOf("en", "hi", "ml"), byName.getValue("lang").enumValues)
        assertNull(byName.getValue("family").enumValues)
        assertNull(byName.getValue("reason").enumValues)
    }

    @Test
    fun aSchemaTheDeviceShapeCannotCarryIsRefused() {
        val extra = coreSchema().replace("\"lang\": {", "\"extra\": { \"type\": \"string\" },\n    \"lang\": {")
        assertTrue(runCatching { DeviceVerdict.detail(extra) }.isFailure)
        val number = coreSchema().replace("\"reason\": { \"type\": \"string\"", "\"reason\": { \"type\": \"integer\"")
        assertTrue(runCatching { DeviceVerdict.detail(number) }.isFailure)
    }

    @Test
    fun theObjectSchemaIsTheCloudSchemaTypedAsTheDeviceClass() {
        val cloud = VerdictSchema.fromCore(coreSchema())
        val obj = DeviceVerdict.objectSchema(coreSchema())
        assertEquals(DeviceVerdict_MlKitCompanion::class, obj.clazz)
        assertEquals(cloud.type, obj.type)
        assertEquals(cloud.title, obj.title)
        assertEquals(cloud.required, obj.required)
        assertEquals(cloud.properties!!.keys, obj.properties!!.keys)
        for ((name, p) in cloud.properties!!) {
            val o = obj.properties!!.getValue(name)
            assertEquals(name, p.type, o.type)
            assertEquals(name, p.enum, o.enum)
        }
    }

    @Test
    fun theDebugBuildRegistersTheDeviceShape() {
        // The META-INF/services entry is in src/debug/resources; these are the debug unit tests.
        assertTrue(DeviceVerdict.registered)
        assertEquals(DeviceVerdict_MlKitCompanion::class, DeviceVerdictProvider().targetClass)
    }

    @Test
    fun theCompanionIsItsOwnSdkObject() {
        val v = decoded("ASK", "none", "r", "en")
        assertSame(v, v.toSdk())
    }
}
