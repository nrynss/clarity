package app.clarity.android.auth

import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.withTimeout
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class SignInActivityTest {
    @Test
    fun signInFinishesBeforeTheFirstSyncCompletes() =
        kotlinx.coroutines.runBlocking {
            val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
            val entered = CountDownLatch(1)
            val release = CountDownLatch(1)
            val finished = CompletableDeferred<Boolean>()
            val job =
                finishSignInAndStartSync(
                    scope,
                    SignedInAccount("opaque-uid"),
                    sync = {
                        entered.countDown()
                        check(release.await(5, TimeUnit.SECONDS))
                    },
                    onFinished = { finished.complete(it) },
                )
            try {
                assertTrue("sign-in returns while the remote write is still pending", withTimeout(5_000) { finished.await() })
                assertTrue("the first sync starts in the background", entered.await(5, TimeUnit.SECONDS))
                assertTrue(job?.isActive == true)
            } finally {
                release.countDown()
                withTimeout(5_000) { job?.join() }
                scope.cancel()
            }
        }

    @Test
    fun signedOutSignInStartsNoSync() {
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
        var syncs = 0
        var result: Boolean? = null
        try {
            val job = finishSignInAndStartSync(scope, null, { syncs++ }, { result = it })
            assertFalse(result == true)
            assertNull(job)
            assertEquals(0, syncs)
        } finally {
            scope.cancel()
        }
    }
}
