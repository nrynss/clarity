package app.clarity.android.submit

import android.util.Log
import app.clarity.android.report.ServerTimestamp
import com.google.android.gms.tasks.Tasks
import com.google.firebase.FirebaseApp
import com.google.firebase.firestore.FirebaseFirestore
import com.google.firebase.firestore.FieldValue

private const val TAG = "ClaritySubmit"
const val SUBMISSIONS_COLLECTION = "submissions"

/**
 * Process-wide Firestore for consented submissions. The instance is taken from the same
 * [FirebaseApp] App Check was installed on in `ClarityApp`, so the SDK attaches the App Check
 * token itself (no manual header). When Firebase is not configured there is no sink: the consent
 * screen degrades to a message and no write is attempted.
 */
object FirestoreSubmission {
    @Volatile
    private var sink: SubmissionSink? = null

    fun init(app: FirebaseApp) {
        sink =
            try {
                FirestoreSubmissionSink(firestoreWriter(FirebaseFirestore.getInstance(app)))
            } catch (e: Exception) {
                Log.w(TAG, "firestore: unavailable; consented submissions disabled (${e.javaClass.simpleName})")
                null
            }
    }

    fun sinkOrNull(): SubmissionSink? = sink
}

/**
 * Writes one document, blocking until Firestore answers; throws on any failure. The only
 * operation a submission needs: there is deliberately no read here.
 */
fun interface DocumentWriter {
    fun set(collection: String, id: String, data: Map<String, Any>)
}

/** The live writer: one awaited `set` on the document, no read and no transaction. */
fun firestoreWriter(firestore: FirebaseFirestore): DocumentWriter =
    DocumentWriter { collection, id, data ->
        Tasks.await(firestore.collection(collection).document(id).set(data))
    }

/**
 * A create-only Firestore sink. It writes the document with a single `set` on its random id and
 * never reads it first. There is no pre-read on purpose (T6.6): the deployed rules deny every
 * client read of a submission (`allow get, list: if false`), so a read-then-write transaction is
 * refused as a whole; and the rules already enforce create-only (`allow update, delete: if
 * false`), so a write to an id that exists is an update and is denied, never an overwrite.
 */
class FirestoreSubmissionSink(private val writer: DocumentWriter) : SubmissionSink {
    override fun create(id: String, document: Map<String, Any>): Boolean =
        try {
            // The only change to the shown map: the sentinel becomes Firestore's server timestamp,
            // which the rules pin to request.time. Every other field is written unchanged.
            val write =
                document.mapValues { (_, value) ->
                    if (value === ServerTimestamp) FieldValue.serverTimestamp() else value
                }
            writer.set(SUBMISSIONS_COLLECTION, id, write)
            true
        } catch (e: Exception) {
            Log.w(TAG, "submission: write failed (${e.javaClass.simpleName})")
            false
        }
}
