package app.clarity.android.model

import java.io.File
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Issue #51's second half: the private preparation must also run from a foreground entry
 * point that is not a model-needing check, so a settled share, tile check or bubble after a
 * background start still prepares the on-device model. The activities need Android to run,
 * so this pins the hook at source level, the way the definitions tests pin their wiring.
 */
class ForegroundPreparationTest {
    private fun repoFile(relative: String): File {
        var dir: File? = File("").absoluteFile
        while (dir != null) {
            val f = File(dir, relative)
            if (f.exists()) return f
            dir = dir.parentFile
        }
        throw AssertionError("$relative not found above the working directory")
    }

    private fun onStartBody(relative: String): String {
        val src = repoFile(relative).readText()
        val start = src.indexOf("override fun onStart()")
        assertTrue("$relative has no onStart", start >= 0)
        val end = src.indexOf("\n    }", start)
        assertTrue("the end of onStart not found in $relative", end > start)
        return src.substring(start, end)
    }

    @Test
    fun theShareAndTileScreenPreparesInOnStart() {
        val body = onStartBody("android/app/src/main/java/app/clarity/android/intake/IntakeActivity.kt")
        assertTrue("the check screen does not ask for the preparation", body.contains("VerdictModels.prepareInBackground()"))
    }

    @Test
    fun theHelperBubblePreparesInOnStart() {
        val body = onStartBody("android/app/src/main/java/app/clarity/android/helper/HelperBubbleActivity.kt")
        assertTrue("the bubble does not ask for the preparation", body.contains("VerdictModels.prepareInBackground()"))
    }
}
