package app.clarity.android.allowlist

import android.util.Log
import app.clarity.android.auth.AuthGateway

private const val TAG = "ClarityAllowlist"

/** A sink for the synced document. Tests use an in-memory fake; the app uses Firestore. */
interface RemoteAllowlistStore {
    fun write(uid: String, document: Map<String, Any>): Boolean
}

/** What happened to a sync attempt. No document content is ever carried in a result. */
enum class SyncResult {
    Synced,
    Failed,
    SkippedSignedOut,
    SkippedUnavailable,
}

/**
 * The T5.5a sync: push the current personal allowlist to the signed-in account's document.
 *
 * The gate is the signed-in state. [AuthGateway.currentAccount] returning null means signed
 * out, unconfigured or unavailable; nothing is written in any of those cases and the local
 * allowlist keeps working exactly as it did before T5.5a. When signed in, exactly one write
 * sends the whole current document (the same shape the phone stores locally) to the account's
 * uid. The remote write is deliberately not under a sync monitor: a pending write must not
 * block later edits from starting their own bounded sync. This class has no Android or Firebase
 * SDK dependency, so a JVM test can pin both sides of the gate against fakes without a phone,
 * credentials or a live project.
 */
class AllowlistSync(
    private val auth: AuthGateway,
    private val local: AllowlistRepository,
    private val remote: RemoteAllowlistStore,
) {
    fun sync(): SyncResult {
        if (!auth.isConfigured()) {
            Log.i(TAG, "sync: sign-in unavailable; nothing written")
            return SyncResult.SkippedUnavailable
        }
        val account = auth.currentAccount()
        if (account == null) {
            Log.i(TAG, "sync: signed out; nothing written")
            return SyncResult.SkippedSignedOut
        }
        val document = local.document().toMap()
        val ok =
            try {
                remote.write(account.uid, document)
            } catch (e: Exception) {
                Log.w(TAG, "sync: write failed (${e.javaClass.simpleName})")
                false
            }
        // Booleans only: sender headers, names and numbers are never logged.
        Log.i(TAG, "sync: write ok=$ok")
        return if (ok) SyncResult.Synced else SyncResult.Failed
    }
}
