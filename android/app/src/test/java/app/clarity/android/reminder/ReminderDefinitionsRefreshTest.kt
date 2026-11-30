package app.clarity.android.reminder

import java.io.File
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * A process that stays alive keeps the pack it started with unless something asks again.
 * The reminder tracker is the app's existing foreground hook, so the first open of a local
 * day must ask for a fresh fetch, not only a tap on the reminder. The tracker needs an
 * Android Activity, so this pins the wiring at source level, the way
 * model/LiveDefinitionsTest pins its handoff; the rule itself is a JVM test in
 * definitions/DefinitionsRefreshTest.
 */
class ReminderDefinitionsRefreshTest {
    private fun tracker(): String {
        var dir: File? = File("").absoluteFile
        while (dir != null) {
            val f = File(dir, "android/app/src/main/java/app/clarity/android/reminder/ReminderOpenTracker.kt")
            if (f.exists()) return f.readText()
            dir = dir.parentFile
        }
        throw AssertionError("ReminderOpenTracker.kt not found above the working directory")
    }

    private fun onActivityStarted(): String {
        val src = tracker()
        val start = src.indexOf("override fun onActivityStarted(")
        assertTrue("onActivityStarted not found", start >= 0)
        val end = src.indexOf("override fun onActivityCreated", start)
        assertTrue("the end of onActivityStarted not found", end > start)
        return src.substring(start, end)
    }

    @Test
    fun theFirstOpenOfALocalDayRefreshesTheDefinitions() {
        val body = onActivityStarted()
        assertTrue(
            "the tracker discards controller.opened's result, so a first open cannot trigger a refresh",
            Regex("""val firstOpen = controller\.opened\(""").containsMatchIn(body),
        )
        assertTrue(
            "the refresh is still gated only on the reminder extra",
            body.contains("DefinitionsRefresh.wanted(firstOpen, fromReminder)"),
        )
        assertTrue("no definitions refresh is asked for", body.contains("Definitions.refresh("))
    }
}
