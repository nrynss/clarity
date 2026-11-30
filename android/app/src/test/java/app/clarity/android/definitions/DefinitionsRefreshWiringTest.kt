package app.clarity.android.definitions

import java.io.File
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * The production `Definitions.refresh` wiring (issue #39): it must run the one round that
 * applies Remote Config's activated pack even when the fetch fails, and it must hand the
 * provider its own read of the activated values. The public entry point needs a
 * `FirebaseApp` and a real device, so this pins it at source level; the round's behaviour
 * itself is pinned on the JVM in [DefinitionsRefreshTest], which fails if the round applies
 * only after a successful fetch.
 */
class DefinitionsRefreshWiringTest {
    private fun source(): String {
        var dir: File? = File("").absoluteFile
        while (dir != null) {
            val f = File(dir, "android/app/src/main/java/app/clarity/android/definitions/Definitions.kt")
            if (f.exists()) return f.readText()
            dir = dir.parentFile
        }
        throw AssertionError("Definitions.kt not found above the working directory")
    }

    private fun refreshBody(): String {
        val src = source()
        val start = src.indexOf("suspend fun refresh(app: FirebaseApp)")
        assertTrue("Definitions.refresh not found", start >= 0)
        return src.substring(start).substringBefore("\n}")
    }

    @Test
    fun theProductionRefreshRunsTheOneFetchAndApplyRound() {
        val body = refreshBody()
        assertTrue(
            "reverting the body to fetch-then-apply-if-successful would drop the activated pack",
            body.contains("DefinitionsRefresher(provider).refresh("),
        )
        assertTrue("the fetch is handed in", body.contains("RemoteConfigGateway.fetch(app)"))
        assertTrue("the activated values are read after the attempt", body.contains("FirebaseRemoteConfig.getInstance(app)"))
        assertFalse("the old apply-only-on-success message is back", body.contains("keeping the current pack"))
    }
}
