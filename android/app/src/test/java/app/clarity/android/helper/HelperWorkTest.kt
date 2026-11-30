package app.clarity.android.helper

import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.cancel
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** A message stays deduped only when its scan finishes and any required warning is posted. */
class HelperWorkTest {
    private val message = Incoming("app.example.chat", null, "Pay the fee now", "Mira Example")

    private fun scope() = CoroutineScope(SupervisorJob() + Dispatchers.Default)

    private suspend fun started(signal: CompletableDeferred<Unit>) = withTimeout(5_000) { signal.await() }

    private suspend fun perform(
        dedupe: Dedupe,
        enabled: () -> Boolean = { true },
        warning: Warning = Warning.FAKE,
        post: (HelperDecision) -> Boolean = { true },
    ) = HelperWork.perform(
        message = message,
        dedupe = dedupe,
        enabled = enabled,
        bubblesOn = { false },
        scan = { HelperDecision(warning, null, null) },
        post = post,
    )

    @Test
    fun aScanThatThrowsIsForgotten() = runBlocking {
        val dedupe = Dedupe()
        assertTrue(dedupe.first(message))
        val scope = scope()
        try {
            val job = HelperWork.submit(message, scope, dedupe) { throw IllegalStateException("scan failed") }
            job.join()
            assertTrue(dedupe.first(message))
        } finally {
            scope.cancel()
        }
    }

    @Test
    fun aRunningScanCancellationIsForgotten() = runBlocking {
        val dedupe = Dedupe()
        assertTrue(dedupe.first(message))
        val scope = scope()
        try {
            val entered = CompletableDeferred<Unit>()
            val job = HelperWork.submit(message, scope, dedupe) {
                entered.complete(Unit)
                awaitCancellation()
            }
            started(entered)
            job.cancel()
            job.join()
            assertTrue(dedupe.first(message))
        } finally {
            scope.cancel()
        }
    }

    @Test
    fun aQueuedScanCancelledBeforeItStartsIsForgotten() = runBlocking {
        val scope = scope()
        val entered = CompletableDeferred<Unit>()
        val blocker = HelperWork.submit(message.copy(text = "blocker"), scope, Dedupe()) {
            entered.complete(Unit)
            awaitCancellation()
        }
        try {
            started(entered)
            val dedupe = Dedupe()
            assertTrue(dedupe.first(message))
            var ran = false
            val queued = HelperWork.submit(message, scope, dedupe) { ran = true }
            queued.cancel()
            queued.join()
            assertFalse(ran)
            assertTrue(dedupe.first(message))
        } finally {
            blocker.cancel()
            scope.cancel()
        }
    }

    @Test
    fun aPostThatThrowsIsForgotten() = runBlocking {
        val dedupe = Dedupe()
        assertTrue(dedupe.first(message))
        val scope = scope()
        try {
            val job = HelperWork.submit(message, scope, dedupe) {
                perform(dedupe) { throw IllegalStateException("post failed") }
            }
            job.join()
            assertTrue(dedupe.first(message))
        } finally {
            scope.cancel()
        }
    }

    @Test
    fun aRequiredPostThatReturnsFalseIsForgotten() = runBlocking {
        val dedupe = Dedupe()
        assertTrue(dedupe.first(message))
        val done = requireNotNull(perform(dedupe) { false })
        assertFalse(done.posted)
        assertTrue(dedupe.first(message))
    }

    @Test
    fun aCompletedScanWithoutWarningStaysSeen() = runBlocking {
        val dedupe = Dedupe()
        assertTrue(dedupe.first(message))
        var posts = 0
        val done = requireNotNull(perform(dedupe, warning = Warning.NONE) { posts++; false })
        assertFalse(done.posted)
        assertEquals(0, posts)
        assertFalse(dedupe.first(message))
    }

    @Test
    fun aSuccessfulPostStaysSeen() = runBlocking {
        val dedupe = Dedupe()
        assertTrue(dedupe.first(message))
        val done = requireNotNull(perform(dedupe) { true })
        assertTrue(done.posted)
        assertFalse(dedupe.first(message))
    }

    @Test
    fun switchingOffBeforeTheScanForgetsTheMessage() = runBlocking {
        val dedupe = Dedupe()
        assertTrue(dedupe.first(message))
        assertNull(perform(dedupe, enabled = { false }))
        assertTrue(dedupe.first(message))
    }
}
