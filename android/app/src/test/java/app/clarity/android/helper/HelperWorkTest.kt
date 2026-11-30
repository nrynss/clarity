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
import org.junit.Assert.assertNotNull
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
        reservation: Dedupe.Reservation,
        enabled: () -> Boolean = { true },
        warning: Warning = Warning.FAKE,
        post: (HelperDecision) -> Boolean = { true },
    ) = HelperWork.perform(
        dedupe = dedupe,
        reservation = reservation,
        enabled = enabled,
        bubblesOn = { false },
        scan = { HelperDecision(warning, null, null) },
        post = post,
    )

    @Test
    fun aScanThatThrowsIsForgotten() = runBlocking {
        val dedupe = Dedupe()
        val reservation = requireNotNull(dedupe.reserve(message))
        val scope = scope()
        try {
            val job = HelperWork.submit(scope, dedupe, reservation) { throw IllegalStateException("scan failed") }
            job.join()
            assertNotNull(dedupe.reserve(message))
        } finally {
            scope.cancel()
        }
    }

    @Test
    fun aRunningScanCancellationIsForgotten() = runBlocking {
        val dedupe = Dedupe()
        val reservation = requireNotNull(dedupe.reserve(message))
        val scope = scope()
        try {
            val entered = CompletableDeferred<Unit>()
            val job = HelperWork.submit(scope, dedupe, reservation) {
                entered.complete(Unit)
                awaitCancellation()
            }
            started(entered)
            job.cancel()
            job.join()
            assertNotNull(dedupe.reserve(message))
        } finally {
            scope.cancel()
        }
    }

    @Test
    fun aQueuedScanCancelledBeforeItStartsIsForgotten() = runBlocking {
        val scope = scope()
        val entered = CompletableDeferred<Unit>()
        val blockerMessage = message.copy(text = "blocker")
        val blockerDedupe = Dedupe()
        val blockerReservation = requireNotNull(blockerDedupe.reserve(blockerMessage))
        val blocker = HelperWork.submit(scope, blockerDedupe, blockerReservation) {
            entered.complete(Unit)
            awaitCancellation()
        }
        try {
            started(entered)
            val dedupe = Dedupe()
            val reservation = requireNotNull(dedupe.reserve(message))
            var ran = false
            val queued = HelperWork.submit(scope, dedupe, reservation) { ran = true }
            queued.cancel()
            queued.join()
            assertFalse(ran)
            assertNotNull(dedupe.reserve(message))
        } finally {
            blocker.cancel()
            scope.cancel()
        }
    }

    @Test
    fun anOldCancellationCannotForgetANewerReservation() = runBlocking {
        var now = 0L
        val dedupe = Dedupe(now = { now }, keepMillis = 100)
        val old = requireNotNull(dedupe.reserve(message))
        val scope = scope()
        try {
            val entered = CompletableDeferred<Unit>()
            val job = HelperWork.submit(scope, dedupe, old) {
                entered.complete(Unit)
                awaitCancellation()
            }
            started(entered)
            now = 100
            val current = requireNotNull(dedupe.reserve(message))

            job.cancel()
            job.join()

            assertNull("the old cancellation must not remove the newer reservation", dedupe.reserve(message))
            dedupe.forget(current)
        } finally {
            scope.cancel()
        }
    }

    @Test
    fun aPostThatThrowsIsForgotten() = runBlocking {
        val dedupe = Dedupe()
        val reservation = requireNotNull(dedupe.reserve(message))
        val scope = scope()
        try {
            val job = HelperWork.submit(scope, dedupe, reservation) {
                perform(dedupe, reservation) { throw IllegalStateException("post failed") }
            }
            job.join()
            assertNotNull(dedupe.reserve(message))
        } finally {
            scope.cancel()
        }
    }

    @Test
    fun aRequiredPostThatReturnsFalseIsForgotten() = runBlocking {
        val dedupe = Dedupe()
        val reservation = requireNotNull(dedupe.reserve(message))
        val done = requireNotNull(perform(dedupe, reservation) { false })
        assertFalse(done.posted)
        assertNotNull(dedupe.reserve(message))
    }

    @Test
    fun aCompletedScanWithoutWarningStaysSeen() = runBlocking {
        val dedupe = Dedupe()
        val reservation = requireNotNull(dedupe.reserve(message))
        var posts = 0
        val done = requireNotNull(perform(dedupe, reservation, warning = Warning.NONE) { posts++; false })
        assertFalse(done.posted)
        assertEquals(0, posts)
        assertNull(dedupe.reserve(message))
    }

    @Test
    fun aSuccessfulPostStaysSeen() = runBlocking {
        val dedupe = Dedupe()
        val reservation = requireNotNull(dedupe.reserve(message))
        val done = requireNotNull(perform(dedupe, reservation) { true })
        assertTrue(done.posted)
        assertNull(dedupe.reserve(message))
    }

    @Test
    fun switchingOffBeforeTheScanForgetsTheMessage() = runBlocking {
        val dedupe = Dedupe()
        val reservation = requireNotNull(dedupe.reserve(message))
        assertNull(perform(dedupe, reservation, enabled = { false }))
        assertNotNull(dedupe.reserve(message))
    }
}
