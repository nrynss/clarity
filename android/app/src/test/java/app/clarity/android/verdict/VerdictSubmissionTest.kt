package app.clarity.android.verdict

import app.clarity.android.R
import app.clarity.android.submit.SubmissionResult
import org.junit.Assert.assertEquals
import org.junit.Test

class VerdictSubmissionTest {
    @Test
    fun aQueuedWriteShowsQueuedRatherThanFailedOrSent() {
        assertEquals(R.string.submit_queued, submissionFeedback(SubmissionResult.QUEUED))
        assertEquals(R.string.submit_done, submissionFeedback(SubmissionResult.SENT))
        assertEquals(R.string.submit_failed, submissionFeedback(SubmissionResult.FAILED))
    }
}
