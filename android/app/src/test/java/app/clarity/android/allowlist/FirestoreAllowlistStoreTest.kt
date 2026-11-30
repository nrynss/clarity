package app.clarity.android.allowlist

import java.io.File
import java.util.concurrent.TimeoutException
import java.util.concurrent.atomic.AtomicInteger
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class FirestoreAllowlistStoreTest {
    @Test
    fun aWriteTimeoutIsOneFailedSyncAttemptWithoutARetry() {
        val calls = AtomicInteger()
        val store =
            FirestoreAllowlistStore { _, _ ->
                calls.incrementAndGet()
                throw TimeoutException("offline")
            }
        assertFalse(store.write("opaque-uid", mapOf("senders" to emptyList<String>())))
        assertEquals(1, calls.get())
    }

    @Test
    fun theLiveAllowlistWriterUsesTheBoundedWait() {
        var dir = File(".").absoluteFile
        var source: File? = null
        for (i in 0..8) {
            val f = File(dir, "app/src/main/java/app/clarity/android/allowlist/FirestoreAllowlistStore.kt")
            val g = File(dir, "android/app/src/main/java/app/clarity/android/allowlist/FirestoreAllowlistStore.kt")
            source = listOf(f, g).firstOrNull { it.isFile }
            if (source != null) break
            dir = dir.parentFile ?: break
        }
        val code = requireNotNull(source).readText()
        assertTrue(code.contains("awaitFirestoreWrite("))
        assertFalse("no unbounded Tasks.await", Regex("""Tasks\.await\s*\(""").containsMatchIn(code))
    }
}
