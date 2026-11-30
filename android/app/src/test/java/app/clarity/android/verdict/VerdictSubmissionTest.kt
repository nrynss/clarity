package app.clarity.android.verdict

import app.clarity.android.R
import app.clarity.android.intake.IntakeOutcome
import app.clarity.android.intake.IntakeResult
import app.clarity.android.intake.IntakeSource
import app.clarity.android.report.ReportChannel
import app.clarity.android.report.ReportRecord
import app.clarity.android.report.SubmissionTextProblem
import app.clarity.android.submit.ConsentContent
import app.clarity.android.submit.SubmissionResult
import app.clarity.android.submit.SubmissionResultSink
import app.clarity.ffi.Reason
import app.clarity.ffi.Stage
import app.clarity.ffi.Verdict
import java.util.concurrent.atomic.AtomicInteger
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Test

class VerdictSubmissionTest {
    @Test
    fun unsubmittableRedactedTextHasVisibleFeedback() {
        assertEquals(R.string.submit_blank, submissionTextFeedback(SubmissionTextProblem.BLANK))
        assertEquals(R.string.submit_too_long, submissionTextFeedback(SubmissionTextProblem.TOO_LONG))
    }

    @Test
    fun aSentThenRepeatDoesNotWriteAgainAndShowsAlreadySent() =
        runBlocking {
            val runner = VerdictRunner(CoroutineScope(SupervisorJob() + Dispatchers.Default))
            val result = IntakeResult(IntakeSource.PASTE, "a message", Verdict.ASK, Verdict.ASK, Stage.NEEDS_MODEL, Reason.CAUTION, emptyList())
            val run = runner.start(IntakeSource.PASTE) { IntakeOutcome.Judged(result) }
            runner.join()
            val id = requireNotNull(runner.submissionId(run))
            val record = requireNotNull(ReportRecord.create(result, ReportChannel.SMS, { it }, id = id))
            val content = requireNotNull(ConsentContent.from(record))
            val calls = AtomicInteger()
            val sink = SubmissionResultSink { _, _ ->
                calls.incrementAndGet()
                SubmissionResult.SENT
            }
            assertEquals(SubmissionResult.SENT, submitOnceForRun(runner, run, content, sink))
            assertEquals(SubmissionResult.ALREADY_SENT, submitOnceForRun(runner, run, content, sink))
            assertEquals(1, calls.get())
            assertEquals(R.string.submit_already_sent, submissionFeedback(SubmissionResult.ALREADY_SENT))
        }

    @Test
    fun aQueuedWriteShowsQueuedRatherThanFailedOrSent() {
        assertEquals(R.string.submit_queued, submissionFeedback(SubmissionResult.QUEUED))
        assertEquals(R.string.submit_done, submissionFeedback(SubmissionResult.SENT))
        assertEquals(R.string.submit_failed, submissionFeedback(SubmissionResult.FAILED))
    }
}
