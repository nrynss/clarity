package app.clarity.android.model

import java.net.SocketException
import java.net.UnknownHostException
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Test

/**
 * T5.3f: the log must name the real cause of a blocked fallback without ever copying an
 * exception's human text (which can carry a URL, a host, a project id, an account, a token, a
 * credential, or words from the person's message). These pin the exact safe strings that
 * [FailureCause.describe] may emit, and prove the text is scanned for codes but never echoed.
 */
class FailureCauseTest {
    /** The SDK's thin wrapper; its own name says only "unknown". */
    private class UnknownException(message: String, cause: Throwable) : RuntimeException(message, cause)

    /** An AI Core background refusal, one of the SDK's *UnknownException classes. */
    private class FirebaseAIOnDeviceUnknownException(message: String) : RuntimeException(message)

    @Test
    fun aBlockedNetworkIsNamedFromTheWholeCauseChain() {
        val blocked = UnknownException("call failed", UnknownHostException("Unable to resolve host verify.notice.example"))
        assertEquals("UnknownException|UnknownHostException", FailureCause.describe(blocked))

        val refused = UnknownException("call failed", SocketException("Connection refused (ECONNREFUSED)"))
        assertEquals("UnknownException|SocketException|ECONNREFUSED", FailureCause.describe(refused))
    }

    @Test
    fun anAiCoreBackgroundRefusalYieldsItsErrorCode() {
        val refusal = FirebaseAIOnDeviceUnknownException("[ErrorCode 30] Background usage is blocked")
        assertEquals("FirebaseAIOnDeviceUnknownException|error_code=30", FailureCause.describe(refusal))
    }

    @Test
    fun humanTextIsScannedForCodesButNeverEchoed() {
        val e =
            UnknownException(
                "https://verify.notice.example/claim?token=NEVER_LOG_TOKEN for Asha Nair 0123456789 " +
                    "account 0001112223 [ErrorCode 30] ECONNREFUSED NEVER_LOG_MARKER",
                UnknownHostException("Unable to resolve host verify.notice.example"),
            )
        val described = FailureCause.describe(e)
        assertEquals("UnknownException|error_code=30|ECONNREFUSED|UnknownHostException", described)
        for (leak in listOf("verify.notice.example", "https", "NEVER_LOG_TOKEN", "NEVER_LOG_MARKER", "Asha", "0123456789", "0001112223", "claim")) {
            assertFalse("$leak leaked into: $described", described.contains(leak))
        }
    }

    @Test
    fun anUnrecognisedFailureStillNamesTheOuterClass() {
        assertEquals("IllegalStateException", FailureCause.describe(IllegalStateException("bad state")))
        assertEquals("RuntimeException", FailureCause.describe(RuntimeException()))
    }

    @Test
    fun theWalkIsBoundedAndCyclicChainsTerminate() {
        // Two exceptions that cause each other must not loop forever, and one name is enough.
        val a = IllegalStateException("a")
        val b = IllegalStateException("b", a)
        a.initCause(b)
        assertEquals("IllegalStateException", FailureCause.describe(a))

        // A deep chain terminates (the walk is capped and de-duplicated); the outer six are all
        // RuntimeException, so the result collapses to that one name rather than looping.
        var deep: Throwable = UnknownHostException("deep")
        repeat(10) { deep = RuntimeException("wrapped", deep) }
        assertEquals("RuntimeException", FailureCause.describe(deep))
    }
}
