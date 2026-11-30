package app.clarity.android

import java.io.File
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * #39 (c): the home screen's start-up check used to call Remote Config directly, so a pack
 * it activated was never handed to the engine and the family catalog fell back to the
 * bundled pack. The check must run through [app.clarity.android.definitions.Definitions]
 * and report the pack decision. `BootChecks.remoteConfig` needs a `FirebaseApp`, so this
 * pins the wiring at source level; the round's decisions are pinned on the JVM in the
 * definitions tests.
 */
class BootChecksDefinitionsTest {
    private fun source(): String {
        var dir: File? = File("").absoluteFile
        while (dir != null) {
            val f = File(dir, "android/app/src/main/java/app/clarity/android/BootChecks.kt")
            if (f.exists()) return f.readText()
            dir = dir.parentFile
        }
        throw AssertionError("BootChecks.kt not found above the working directory")
    }

    private fun remoteConfigBody(): String {
        val src = source()
        val start = src.indexOf("suspend fun remoteConfig(")
        assertTrue("BootChecks.remoteConfig not found", start >= 0)
        return src.substring(start).substringBefore("suspend fun aiLogic(")
    }

    @Test
    fun theHomeScreenFetchRunsThroughTheDefinitionsRefresh() {
        val body = remoteConfigBody()
        assertTrue("the home screen fetch does not adopt the activated pack", body.contains("Definitions.refresh(app)"))
        assertFalse("the gateway is called directly again", body.contains("RemoteConfigGateway.fetch("))
        assertTrue("the reported line names the pack decision", body.contains("round.pack"))
    }
}
