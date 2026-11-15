package app.clarity.android.model

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * T5.6's handoff, fixed in T5.3c: `CoreTextEngine.judgeWithModel` hands [FfiMessageCore] the
 * live definitions pack, the same snapshot it assessed the message with, so the prompt's
 * projection and the answer's family check see the delivered families.
 *
 * This reads the source, because the JVM tests cannot load the arm64 core that `assess`,
 * `assemblePrompt` and `finalizeModelVerdict` call (see [ModelStageTest]).
 */
class LiveDefinitionsTest {
    private fun repoFile(relative: String): File {
        var dir: File? = File("").absoluteFile
        while (dir != null) {
            val f = File(dir, relative)
            if (f.exists()) return f
            dir = dir.parentFile
        }
        throw AssertionError("$relative not found above the working directory")
    }

    private fun judgeWithModelBody(): String {
        val src = repoFile("android/app/src/main/java/app/clarity/android/intake/IntakeEngine.kt").readText()
        val engine = src.substring(src.indexOf("object CoreTextEngine"))
        val start = engine.indexOf("override suspend fun judgeWithModel(")
        assertTrue("CoreTextEngine.judgeWithModel not found", start >= 0)
        val end = engine.indexOf("private inline fun", start)
        assertTrue("the end of judgeWithModel not found", end > start)
        return engine.substring(start, end)
    }

    @Test
    fun judgeWithModelPassesTheLiveDefinitionsToTheModelCore() {
        val body = judgeWithModelBody()
        val snapshot = Regex("""val (\w+) = Definitions\.current\b""").find(body)
        assertTrue("judgeWithModel takes no snapshot of Definitions.current", snapshot != null)
        val name = snapshot!!.groupValues[1]
        val cores = Regex("""FfiMessageCore\(\s*([^,]+),""").findAll(body).map { it.groupValues[1].trim() }.toList()
        assertEquals("the model core's definitions argument", listOf(name), cores)
        val assessed = Regex("""\bassess\(\s*([^,]+),""").findAll(body).map { it.groupValues[1].trim() }.toList()
        assertEquals("the assessment's definitions argument", listOf(name), assessed)
        assertFalse(body.contains("FfiMessageCore(null"))
    }
}
