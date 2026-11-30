package app.clarity.android.submit

import android.util.Log
import app.clarity.android.report.ServerTimestamp
import com.google.android.gms.tasks.Task
import com.google.android.gms.tasks.Tasks
import com.google.firebase.FirebaseApp
import com.google.firebase.firestore.FieldValue
import com.google.firebase.firestore.FirebaseFirestore
import java.util.concurrent.TimeUnit
import java.util.concurrent.TimeoutException

private const val TAG = "ClaritySubmit"
const val SUBMISSIONS_COLLECTION = "submissions"

/** One bound for both Firestore writes; a timeout leaves the SDK's local write queued. */
internal const val FIRESTORE_WRITE_TIMEOUT_SECONDS = 20L

/** A bounded wait, with an injectable awaiter so JVM tests need no Firebase or Android main looper. */
internal fun <T> awaitFirestoreWrite(
    task: Task<T>,
    timeoutSeconds: Long = FIRESTORE_WRITE_TIMEOUT_SECONDS,
    awaiter: (Task<T>, Long, TimeUnit) -> T = { actual, timeout, unit -> Tasks.await(actual, timeout, unit) },
): T = awaiter(task, timeoutSeconds, TimeUnit.SECONDS)

/** Whether a consented write was acknowledged, is still queued, or failed. */
enum class SubmissionResult { SENT, ALREADY_SENT, QUEUED, FAILED }

/** The result-preserving sink used by the consent screen; tests supply an in-memory fake. */
fun interface SubmissionResultSink {
    fun createResult(id: String, document: Map<String, Any>): SubmissionResult
}

/** Same consent gate as [Submission.send], keeping a queued timeout distinct from failure. */
fun Submission.sendResult(content: ConsentContent, consent: Consent, sink: SubmissionResultSink): SubmissionResult =
    if (consent is Consent.Accepted) sink.createResult(content.documentId, content.document) else SubmissionResult.FAILED

/**
 * Process-wide Firestore for consented submissions. The instance is taken from the same
 * [FirebaseApp] App Check was installed on in `ClarityApp`, so the SDK attaches the App Check
 * token itself (no manual header). When Firebase is not configured there is no sink: the consent
 * screen degrades to a message and no write is attempted.
 */
object FirestoreSubmission {
    @Volatile
    private var sink: SubmissionResultSink? = null

    fun init(app: FirebaseApp) {
        sink =
            try {
                FirestoreSubmissionSink(firestoreWriter(FirebaseFirestore.getInstance(app)))
            } catch (e: Exception) {
                Log.w(TAG, "firestore: unavailable; consented submissions disabled (${e.javaClass.simpleName})")
                null
            }
    }

    fun sinkOrNull(): SubmissionResultSink? = sink
}

/**
 * Writes one document, blocking until Firestore answers; throws on any failure. The only
 * operation a submission needs: there is deliberately no read here.
 */
fun interface DocumentWriter {
    fun set(collection: String, id: String, data: Map<String, Any>)
}

/** The live writer: one bounded `set` on the document, no read and no transaction. */
fun firestoreWriter(firestore: FirebaseFirestore): DocumentWriter =
    DocumentWriter { collection, id, data ->
        awaitFirestoreWrite(firestore.collection(collection).document(id).set(data))
    }

/**
 * A create-only Firestore sink. It writes the document with a single `set` on its random id and
 * never reads it first. There is no pre-read on purpose (T6.6): the deployed rules deny every
 * client read of a submission (`allow get, list: if false`), so a read-then-write transaction is
 * refused as a whole; and the rules already enforce create-only (`allow update, delete: if
 * false`), so a write to an id that exists is an update and is denied, never an overwrite.
 */
class FirestoreSubmissionSink(private val writer: DocumentWriter) : SubmissionSink, SubmissionResultSink {
    override fun create(id: String, document: Map<String, Any>): Boolean = createResult(id, document) == SubmissionResult.SENT

    override fun createResult(id: String, document: Map<String, Any>): SubmissionResult =
        try {
            // The only change to the shown map: the sentinel becomes Firestore's server timestamp,
            // which the rules pin to request.time. Every other field is written unchanged.
            val write =
                document.mapValues { (_, value) ->
                    if (value === ServerTimestamp) FieldValue.serverTimestamp() else value
                }
            writer.set(SUBMISSIONS_COLLECTION, id, write)
            SubmissionResult.SENT
        } catch (e: TimeoutException) {
            Log.w(TAG, "submission: write timed out; still queued")
            SubmissionResult.QUEUED
        } catch (e: Exception) {
            Log.w(TAG, "submission: write failed (${e.javaClass.simpleName})")
            SubmissionResult.FAILED
        }
}
