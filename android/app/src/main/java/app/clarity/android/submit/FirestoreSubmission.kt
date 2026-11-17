package app.clarity.android.submit

import android.util.Log
import app.clarity.android.report.ServerTimestamp
import com.google.android.gms.tasks.Tasks
import com.google.firebase.FirebaseApp
import com.google.firebase.firestore.FirebaseFirestore
import com.google.firebase.firestore.FieldValue
import com.google.firebase.firestore.Transaction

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
                FirestoreSubmissionSink(FirebaseFirestore.getInstance(app))
            } catch (e: Exception) {
                Log.w(TAG, "firestore: unavailable; consented submissions disabled (${e.javaClass.simpleName})")
                null
            }
    }

    fun sinkOrNull(): SubmissionSink? = sink
}

/**
 * A create-only Firestore sink. A transaction checks the document first and refuses to touch it
 * when it already exists; the rules deny `update` and `delete` as a second line of defence.
 */
class FirestoreSubmissionSink(private val firestore: FirebaseFirestore) : SubmissionSink {
    override fun create(id: String, document: Map<String, Any>): Boolean =
        try {
            // The only change to the shown map: the sentinel becomes Firestore's server timestamp,
            // which the rules pin to request.time. Every other field is written unchanged.
            val write =
                document.mapValues { (_, value) ->
                    if (value === ServerTimestamp) FieldValue.serverTimestamp() else value
                }
            val create =
                Transaction.Function<Boolean> { tx ->
                    val ref = firestore.collection(SUBMISSIONS_COLLECTION).document(id)
                    if (tx.get(ref).exists()) false else { tx.set(ref, write); true }
                }
            Tasks.await(firestore.runTransaction(create))
        } catch (e: Exception) {
            Log.w(TAG, "submission: write failed (${e.javaClass.simpleName})")
            false
        }
}
