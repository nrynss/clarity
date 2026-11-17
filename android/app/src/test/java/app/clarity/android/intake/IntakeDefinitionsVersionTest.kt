package app.clarity.android.intake

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * T6.1a: the report's `definitions_version` is the version the loaded pack declares
 * in its own JSON, not T5.6's Remote Config delivery marker. The JVM tests cannot
 * load the arm64 core that `CompiledDefinitions.version()` calls (see
 * model/LiveDefinitionsTest), so this pins the engine's wiring at source level;
 * the accessor itself is pinned at runtime in ffi/tests/surface.rs.
 */
class IntakeDefinitionsVersionTest {
    private fun engine(): String {
        var dir: File? = File("").absoluteFile
        while (dir != null) {
            val f = File(dir, "android/app/src/main/java/app/clarity/android/intake/IntakeEngine.kt")
            if (f.exists()) return f.readText().substringAfter("object CoreTextEngine")
            dir = dir.parentFile
        }
        throw AssertionError("IntakeEngine.kt not found above the working directory")
    }

    @Test
    fun bothEntryPointsRecordTheLoadedPacksOwnVersion() {
        val engine = engine()
        // The deterministic (`judge`) and model (`check`) paths each take one snapshot
        // of the live pack and derive the version they hand to `result` from that pack.
        assertEquals(2, Regex("""packVersion\(defs\)""").findAll(engine).count())
        assertTrue("judge keeps its definitions snapshot", Regex("""withAssessment\(text\) \{ defs,""").containsMatchIn(engine))
        assertTrue("check keeps its definitions snapshot", Regex("""val defs = Definitions\.current""").containsMatchIn(engine))
    }

    @Test
    fun thePackVersionFallsBackOnlyWhenNoPackIsLoaded() {
        val engine = engine()
        val helper = Regex("""private fun packVersion\(defs: CompiledDefinitions\?\): Long = (.+)""").find(engine)
        assertTrue("packVersion helper not found", helper != null)
        val body = helper!!.groupValues[1]
        assertTrue("the pack's own version is read", body.contains("defs?.version()"))
        assertTrue("the bundled fallback applies", body.contains("BUNDLED_DEFINITIONS_VERSION"))
        assertFalse("the Remote Config marker is not the source", body.contains("activeVersion"))
    }

    @Test
    fun theRemoteConfigMarkerNeverSetsTheReportVersion() {
        val engine = engine()
        assertFalse("the engine no longer reads Definitions.activeVersion", engine.contains("Definitions.activeVersion"))
        assertFalse("the old activeVersion helper is gone", engine.contains("activeVersion()"))
    }
}
