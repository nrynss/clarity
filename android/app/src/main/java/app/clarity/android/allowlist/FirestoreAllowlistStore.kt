package app.clarity.android.allowlist

import android.util.Log
import app.clarity.android.submit.awaitFirestoreWrite
import com.google.firebase.firestore.FirebaseFirestore
import java.util.concurrent.TimeoutException

private const val TAG = "ClarityAllowlist"

/** The Firestore collection; one document per Firebase Auth uid (the signed-in account). */
const val ALLOWLISTS_COLLECTION = "allowlists"

/**
 * The app's remote sink: a whole-document `set` on `allowlists/{uid}`, using the same
 * App Check-initialised [FirebaseFirestore] instance as the rest of the app so the SDK
 * attaches its token. The rules give only the owner write access and deny every read.
 */
class FirestoreAllowlistStore(private val writer: (String, Map<String, Any>) -> Unit) : RemoteAllowlistStore {
    constructor(firestore: FirebaseFirestore) : this({ uid, document ->
        awaitFirestoreWrite(firestore.collection(ALLOWLISTS_COLLECTION).document(uid).set(document))
    })

    override fun write(uid: String, document: Map<String, Any>): AllowlistWriteResult =
        try {
            writer(uid, document)
            AllowlistWriteResult.SYNCED
        } catch (e: TimeoutException) {
            Log.w(TAG, "firestore sync: write timed out; still queued")
            AllowlistWriteResult.QUEUED
        } catch (e: Exception) {
            Log.w(TAG, "firestore sync: write failed (${e.javaClass.simpleName})")
            AllowlistWriteResult.FAILED
        }
}
