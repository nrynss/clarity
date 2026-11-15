package app.clarity.android.definitions

import android.util.Log
import app.clarity.ffi.ClarityFfiException
import app.clarity.ffi.CompiledDefinitions
import app.clarity.ffi.NoHandle
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.int
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNotSame
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * The delivery provider's decisions, on the JVM (which cannot load the core library):
 * the bundled pack is adopted; a pack that fails validation is rejected, logged, and the
 * current pack is kept — and the rejection is the live loader's, since the provider hands
 * every pack to the same `CompiledDefinitions.fromJson` entry point and the fakes below
 * throw the same exception kinds that loader throws (`ClarityFfiException.Json` for
 * bytes that are not JSON, `ClarityFfiException.Invalid` for a broken rule; the kinds are
 * pinned in the core's tests and `ffi/tests/surface.rs`); a valid fetched pack replaces
 * the bundled one; and `DEFINITIONS_VERSION` gates re-validation of an already-active
 * version. What counts as a corrupt pack is the core loader's business, pinned in Rust.
 */
class DefinitionsProviderTest {
    /** One bundle-shaped pack: schema 1, version 1, at least one family. */
    private val bundledPack =
        """{"schema":1,"version":1,"generated_by":"gemini-4-carbon","families":[{"id":"gas-water-cut"}]}"""

    /** A different valid pack, as a newer delivery would carry. */
    private val fetchedPack =
        """{"schema":1,"version":2,"generated_by":"gemini-4-carbon","families":[{"id":"courier-fee"},{"id":"gas-water-cut"}]}"""

    /** Truncated mid-family, the way a cut-off Remote Config value or bad publish arrives. */
    private val truncatedPack = """{"schema":1,"version":2,"families":[{"id":"cour"""

    /** Well-formed JSON that breaks a validation rule, the way a bad publish arrives. */
    private val badSchemaPack = """{"schema":99,"version":3,"families":[{"id":"kyc-block"}]}"""

    /**
     * Stands in for `CompiledDefinitions.fromJson`. Accepts a pack-shaped object with
     * schema 1 and a family; rejects with the same exception kinds as the live loader.
     * A fresh handle per call, so a kept pack and an adopted one are distinct objects.
     */
    private class Loader : (String) -> CompiledDefinitions {
        val asked = mutableListOf<String>()

        override fun invoke(json: String): CompiledDefinitions {
            asked += json
            val root =
                try {
                    Json.parseToJsonElement(json).jsonObject
                } catch (e: IllegalArgumentException) {
                    throw ClarityFfiException.Json("not valid JSON: ${e.message?.take(120)}")
                }
            val schema = root["schema"]?.jsonPrimitive?.int
            if (schema != 1) throw ClarityFfiException.Invalid(listOf("schema: $schema"))
            val families = root["families"]?.jsonArray
            if (families == null || families.isEmpty()) throw ClarityFfiException.Invalid(listOf("no_families"))
            return CompiledDefinitions(NoHandle)
        }
    }

    private class LogSpy : (Int, String) -> Unit {
        val lines = mutableListOf<Pair<Int, String>>()

        override fun invoke(priority: Int, message: String) {
            lines += priority to message
        }

        fun count(priority: Int, needle: String) = lines.count { it.first == priority && it.second.contains(needle) }
    }

    @Test
    fun theBundledPackIsAdoptedAndBecomesCurrent() {
        val loader = Loader()
        val spy = LogSpy()
        val p = DefinitionsProvider(loader, spy)
        val out = p.adoptBundled(bundledPack)
        assertEquals(Decision.ADOPTED, out.decision)
        assertEquals(bundledPack, loader.asked.single())
        assertNotNull(p.current)
        assertEquals(DefinitionsProvider.NO_VERSION, p.activeVersion)
        assertEquals(1, spy.lines.size)
        assertEquals(Log.INFO, spy.lines.single().first)
        assertTrue(spy.lines.single().second.contains("bundled adopted"))
    }

    @Test
    fun aCorruptBundledPackIsRejectedAndLoggedWithNoPackKept() {
        val loader = Loader()
        val spy = LogSpy()
        val p = DefinitionsProvider(loader, spy)
        val out = p.adoptBundled(truncatedPack)
        assertEquals(Decision.REJECTED, out.decision)
        assertNull(p.current)
        assertEquals(DefinitionsProvider.NO_VERSION, p.activeVersion)
        assertTrue(out.reason.contains("Json"))
        assertEquals(1, spy.count(Log.WARN, "bundled rejected"))
    }

    @Test
    fun aCorruptFetchedPackIsRejectedAndLoggedWithTheCurrentKept() {
        val loader = Loader()
        val spy = LogSpy()
        val p = DefinitionsProvider(loader, spy)
        p.adoptBundled(bundledPack)
        val kept = p.current
        val out = p.onRemoteConfig(truncatedPack, 2)
        assertEquals(Decision.REJECTED, out.decision)
        assertSame(kept, p.current)
        assertEquals(DefinitionsProvider.NO_VERSION, p.activeVersion)
        assertEquals(1, spy.count(Log.WARN, "rejected version=2"))
        assertTrue(spy.lines.last().second.contains("keeping the current pack"))
    }

    @Test
    fun aPackThatBreaksAValidationRuleIsRejectedTheSameWay() {
        val loader = Loader()
        val spy = LogSpy()
        val p = DefinitionsProvider(loader, spy)
        p.adoptBundled(bundledPack)
        val kept = p.current
        val out = p.onRemoteConfig(badSchemaPack, 3)
        assertEquals(Decision.REJECTED, out.decision)
        assertSame(kept, p.current)
        assertEquals(DefinitionsProvider.NO_VERSION, p.activeVersion)
        assertEquals(1, spy.count(Log.WARN, "rejected version=3"))
    }

    @Test
    fun aValidFetchedPackReplacesTheBundledOne() {
        val loader = Loader()
        val p = DefinitionsProvider(loader, LogSpy())
        p.adoptBundled(bundledPack)
        val bundledDefs = p.current
        val out = p.onRemoteConfig(fetchedPack, 2)
        assertEquals(Decision.ADOPTED, out.decision)
        assertEquals(2L, p.activeVersion)
        assertNotNull(p.current)
        assertNotSame(bundledDefs, p.current)
        assertEquals(listOf(bundledPack, fetchedPack), loader.asked)
    }

    @Test
    fun theVersionGateSkipsRevalidationOfTheActiveVersion() {
        val loader = Loader()
        val spy = LogSpy()
        val p = DefinitionsProvider(loader, spy)
        p.adoptBundled(bundledPack)
        p.onRemoteConfig(fetchedPack, 2)
        val kept = p.current
        loader.asked.clear()
        // Well-formed bytes under the already-active version marker: skipped, never loaded.
        val sameVersionOtherBytes = """{"schema":1,"version":2,"families":[{"id":"tax-refund"}]}"""
        val out = p.onRemoteConfig(sameVersionOtherBytes, 2)
        assertEquals(Decision.SKIPPED_ACTIVE, out.decision)
        assertTrue(loader.asked.isEmpty())
        assertSame(kept, p.current)
        assertEquals(2L, p.activeVersion)
        assertEquals(1, spy.count(Log.INFO, "already active"))
    }

    @Test
    fun anEmptyRemotePackKeepsTheCurrentPack() {
        val loader = Loader()
        val p = DefinitionsProvider(loader, LogSpy())
        p.adoptBundled(bundledPack)
        val kept = p.current
        val out = p.onRemoteConfig("", 4)
        assertEquals(Decision.EMPTY, out.decision)
        assertSame(kept, p.current)
        assertEquals(listOf(bundledPack), loader.asked)
    }

    @Test
    fun aRejectedVersionStaysInactiveAndCanBeRetried() {
        val loader = Loader()
        val p = DefinitionsProvider(loader, LogSpy())
        p.adoptBundled(bundledPack)
        p.onRemoteConfig(truncatedPack, 2)
        assertEquals(DefinitionsProvider.NO_VERSION, p.activeVersion)
        val out = p.onRemoteConfig(fetchedPack, 2)
        assertEquals(Decision.ADOPTED, out.decision)
        assertEquals(2L, p.activeVersion)
    }
}
