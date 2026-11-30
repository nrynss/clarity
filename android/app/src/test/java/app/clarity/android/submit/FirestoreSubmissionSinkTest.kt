package app.clarity.android.submit

import app.clarity.android.report.ServerTimestamp
import com.google.android.gms.tasks.Task
import com.google.android.gms.tasks.Tasks
import com.google.firebase.firestore.FieldValue
import java.io.File
import java.util.concurrent.TimeUnit
import java.util.concurrent.TimeoutException
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * The submission write (T6.6). The deployed rules deny every client read of a submission, so the
 * write must not read first: a read-then-write transaction was refused as a whole on the phone.
 */
class FirestoreSubmissionSinkTest {
    private class RecordingWriter(private val failure: Exception? = null) : DocumentWriter {
        val calls = mutableListOf<Triple<String, String, Map<String, Any>>>()

        override fun set(collection: String, id: String, data: Map<String, Any>) {
            calls += Triple(collection, id, data)
            failure?.let { throw it }
        }
    }

    private val document: Map<String, Any> =
        mapOf("schema" to 1, "text" to "redacted", "verdict" to "FAKE", "created_at" to ServerTimestamp)

    @Test
    fun aSubmissionIsOneSetOnItsIdAndNothingElse() {
        val writer = RecordingWriter()
        assertTrue(FirestoreSubmissionSink(writer).create("AbC123", document))
        assertEquals(1, writer.calls.size)
        val (collection, id, data) = writer.calls.single()
        assertEquals(SUBMISSIONS_COLLECTION, collection)
        assertEquals("AbC123", id)
        assertEquals(document.keys, data.keys)
        assertTrue("the sentinel becomes the server timestamp", data["created_at"] is FieldValue)
        assertEquals("redacted", data["text"])
    }

    @Test
    fun aFailedWriteReportsFailure() {
        val writer = RecordingWriter(IllegalStateException("PERMISSION_DENIED"))
        assertFalse(FirestoreSubmissionSink(writer).create("AbC123", document))
        assertEquals("one attempt, no retry", 1, writer.calls.size)
    }

    @Test
    fun aTimedOutWriteIsNotReportedAsSentOrFailed() {
        val timeout = TimeoutException("offline")
        assertFalse(FirestoreSubmissionSink(RecordingWriter(timeout)).create("AbC123", document))
        assertEquals(SubmissionResult.QUEUED, FirestoreSubmissionSink(RecordingWriter(timeout)).createResult("AbC123", document))
    }

    @Test
    fun aFirestoreWaitUsesABoundedTimeout() {
        val task: Task<String> = Tasks.forResult("value")
        var seenTimeout: Long? = null
        var seenUnit: TimeUnit? = null
        val answer =
            awaitFirestoreWrite(task, timeoutSeconds = 7) { actual, timeout, unit ->
                assertSame(task, actual)
                seenTimeout = timeout
                seenUnit = unit
                "answered"
            }
        assertEquals("answered", answer)
        assertEquals(7L, seenTimeout)
        assertEquals(TimeUnit.SECONDS, seenUnit)
        assertEquals(20L, FIRESTORE_WRITE_TIMEOUT_SECONDS)
    }

    @Test
    fun theLiveWriterUsesTheBoundedWait() {
        var dir = File(".").absoluteFile
        var source: File? = null
        for (i in 0..8) {
            val f = File(dir, "app/src/main/java/app/clarity/android/submit/FirestoreSubmission.kt")
            val g = File(dir, "android/app/src/main/java/app/clarity/android/submit/FirestoreSubmission.kt")
            source = listOf(f, g).firstOrNull { it.isFile }
            if (source != null) break
            dir = dir.parentFile ?: break
        }
        val code =
            requireNotNull(source)
                .readText()
                .substringAfter("fun firestoreWriter(")
                .substringBefore("class FirestoreSubmissionSink")
        assertTrue(code.contains("awaitFirestoreWrite("))
        assertFalse("no unbounded Tasks.await", Regex("""Tasks\.await\s*\(""").containsMatchIn(code))
    }

    @Test
    fun theWritePathNeverReadsOrRunsATransaction() {
        var dir = File(".").absoluteFile
        var source: File? = null
        for (i in 0..8) {
            val f = File(dir, "app/src/main/java/app/clarity/android/submit/FirestoreSubmission.kt")
            val g = File(dir, "android/app/src/main/java/app/clarity/android/submit/FirestoreSubmission.kt")
            source = listOf(f, g).firstOrNull { it.isFile }
            if (source != null) break
            dir = dir.parentFile ?: break
        }
        val code =
            requireNotNull(source) { "FirestoreSubmission.kt not found" }
                .readLines()
                .filterNot { it.trimStart().startsWith("*") || it.trimStart().startsWith("//") || it.trimStart().startsWith("/**") }
                .joinToString("\n")
        assertFalse("no transaction", code.contains("runTransaction") || code.contains("Transaction"))
        assertFalse("no document read", code.contains(".get(") || code.contains("getDocument"))
        assertTrue("one set", code.contains(".set(data)"))
    }
}
