package app.clarity.android.allowlist

import android.util.Log
import com.google.android.gms.tasks.Tasks
import com.google.firebase.firestore.FirebaseFirestore

private const val TAG = "ClarityAllowlist"

/** The Firestore collection; one document per Firebase Auth uid (the signed-in account). */
const val ALLOWLISTS_COLLECTION = "allowlists"

/**
 * The app's remote sink: a whole-document `set` on `allowlists/{uid}`, using the same
 * App Check-initialised [FirebaseFirestore] instance as the rest of the app so the SDK
 * attaches its token. The rules give only the owner write access and deny every read.
 */
class FirestoreAllowlistStore(private val firestore: FirebaseFirestore) : RemoteAllowlistStore {
    override fun write(uid: String, document: Map<String, Any>): Boolean =
        try {
            Tasks.await(firestore.collection(ALLOWLISTS_COLLECTION).document(uid).set(document))
            true
        } catch (e: Exception) {
            Log.w(TAG, "firestore sync: write failed (${e.javaClass.simpleName})")
            false
        }
}
