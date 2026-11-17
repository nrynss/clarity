package app.clarity.android.telemetry

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** JVM proof of the release-only gate and of the "counts only" event shape. No Firebase, no device. */
class JudgeVisitTelemetryTest {
    private data class Written(val day: String, val event: OpenEvent)

    private class RecordingCounter : OpenCounter {
        val written = mutableListOf<Written>()
        override fun record(day: String, event: OpenEvent) {
            written += Written(day, event)
        }
    }

    private val day = "2026-11-17"

    @Test
    fun aReleaseOpenWritesExactlyOneEventWithNoFields() {
        val sink = RecordingCounter()
        assertTrue(JudgeVisitTelemetry.recordOpen(true, day, sink))
        assertEquals(1, sink.written.size)
        assertEquals(day, sink.written[0].day)
        assertEquals(JudgeVisitTelemetry.OPEN_EVENT, sink.written[0].event.name)
        assertTrue("an open has no parameters at all", sink.written[0].event.parameters.isEmpty())
        assertEquals("judge_app_open", JudgeVisitTelemetry.OPEN_EVENT)
    }

    @Test
    fun aDebugOrTestBuildNeverWritesAnOpen() {
        val sink = RecordingCounter()
        assertFalse(JudgeVisitTelemetry.recordOpen(false, day, sink))
        assertFalse("a second debug start still writes nothing", JudgeVisitTelemetry.recordOpen(false, day, sink))
        assertTrue(sink.written.isEmpty())
    }

    @Test
    fun theFakeCounterCountsOpensPerDayOnly() {
        val counter = DailyOpenCounter()
        JudgeVisitTelemetry.recordOpen(true, "2026-11-17", counter)
        JudgeVisitTelemetry.recordOpen(true, "2026-11-17", counter)
        JudgeVisitTelemetry.recordOpen(true, "2026-11-18", counter)
        // Debug opens, even against the real counter, do not increment it.
        JudgeVisitTelemetry.recordOpen(false, "2026-11-18", counter)

        assertEquals(2, counter.countOn("2026-11-17"))
        assertEquals(1, counter.countOn("2026-11-18"))
        assertEquals(3, counter.total())
        assertEquals(setOf("2026-11-17", "2026-11-18"), counter.days())
    }

    @Test
    fun noEventCanCarryAnythingThatIdentifiesSomeone() {
        val counter = DailyOpenCounter()
        val sink =
            object : OpenCounter {
                val events = mutableListOf<OpenEvent>()
                override fun record(day: String, event: OpenEvent) {
                    events += event
                    counter.record(day, event)
                }
            }
        repeat(5) { JudgeVisitTelemetry.recordOpen(true, day, sink) }

        assertEquals(5, sink.events.size)
        for (event in sink.events) {
            // An exact match: adding any field to the event, or any parameter, breaks it.
            assertEquals("OpenEvent(name=judge_app_open, parameters={})", event.toString())
            assertTrue(event.parameters.isEmpty())
        }
        assertEquals(5, counter.total())
    }

    @Test
    fun anUnwiredBuildKeepsCountingEvenThoughItStoresNothing() {
        // A release build with no analytics configured still takes the release branch; the
        // no-op sink is the safe default and proves nothing is required to compile it.
        assertTrue(JudgeVisitTelemetry.recordOpen(true, day, NoOpCounter))
        assertFalse(JudgeVisitTelemetry.recordOpen(false, day, NoOpCounter))
    }
}
