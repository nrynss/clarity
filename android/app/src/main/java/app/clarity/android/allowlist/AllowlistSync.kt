package app.clarity.android.allowlist

import android.util.Log
import app.clarity.android.auth.AuthGateway

private const val TAG = "ClarityAllowlist"

/** Whether the remote allowlist write was acknowledged, is queued, or failed. */
enum class AllowlistWriteResult { SYNCED, QUEUED, FAILED }

/** A sink for the synced document. Tests use an in-memory fake; the app uses Firestore. */
interface RemoteAllowlistStore {
    fun write(uid: String, document: Map<String, Any>): AllowlistWriteResult
}

/** What happened to a sync attempt. No document content is ever carried in a result. */
enum class SyncResult {
    Synced,
    Queued,
    Failed,
    SkippedSignedOut,
    SkippedUnavailable,
}

/**
 * The T5.5a sync: push the current personal allowlist to the signed-in account's document.
 *
 * The gate is the signed-in state. [AuthGateway.currentAccount] returning null means signed
 * out, unconfigured or unavailable; nothing is written in any of those cases and the local
 * allowlist keeps working exactly as it did before T5.5a. When signed in, writes send the whole
 * current document (the same shape the phone stores locally) to the account's uid. One caller
 * owns the remote writes at a time, but never holds the sync monitor across
 * I/O. Later edits mark a newer snapshot pending and return [SyncResult.Queued] immediately;
 * the owner writes that latest snapshot after its current write, so an older snapshot cannot
 * land last. This class has no Firebase SDK dependency, so JVM tests pin the ordering and gate
 * against fakes without a phone, credentials or a live project.
 */
class AllowlistSync(
    private val auth: AuthGateway,
    private val local: AllowlistRepository,
    private val remote: RemoteAllowlistStore,
    private val snapshot: () -> Map<String, Any> = { local.document().toMap() },
) {
    private class Pending(val uid: String)

    private val lock = Any()
    private var writing = false
    private var pending: Pending? = null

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
        val owner =
            synchronized(lock) {
                if (writing) {
                    pending = Pending(account.uid)
                    false
                } else {
                    writing = true
                    true
                }
            }
        if (!owner) return SyncResult.Queued

        var uid = account.uid
        var lastDocument: Map<String, Any>? = null
        var result: SyncResult = SyncResult.Failed
        try {
            while (true) {
                // Snapshot outside the monitor. A concurrent edit can update the repository and
                // queue another sync while this caller is paused here or blocked in remote I/O.
                val document = snapshot()
                if (document != lastDocument) {
                    result = write(uid, document)
                    lastDocument = document
                }
                val next =
                    synchronized(lock) {
                        pending?.also { pending = null } ?: run {
                            writing = false
                            null
                        }
                    }
                if (next == null) return result
                uid = next.uid
            }
        } catch (e: Exception) {
            synchronized(lock) {
                writing = false
                pending = null
            }
            Log.w(TAG, "sync: snapshot failed (${e.javaClass.simpleName})")
            return SyncResult.Failed
        }
    }

    private fun write(uid: String, document: Map<String, Any>): SyncResult =
        try {
            when (remote.write(uid, document)) {
                AllowlistWriteResult.SYNCED -> SyncResult.Synced
                AllowlistWriteResult.QUEUED -> SyncResult.Queued
                AllowlistWriteResult.FAILED -> SyncResult.Failed
            }
        } catch (e: Exception) {
            Log.w(TAG, "sync: write failed (${e.javaClass.simpleName})")
            SyncResult.Failed
        }
}
