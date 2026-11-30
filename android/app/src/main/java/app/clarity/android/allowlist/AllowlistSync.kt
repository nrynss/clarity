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
 * current document (the same shape the phone stores locally) to the account's uid. Account
 * state is read and registered under the ordering lock. One caller owns remote writes at a
 * time, but never holds that lock across I/O. Later edits mark a newer request pending and
 * return [SyncResult.Queued] immediately; the owner writes the latest request after its current
 * write. Account changes invalidate older generations, and sign-out drops pending old-account
 * work. This class has no Firebase SDK dependency, so JVM tests pin the ordering and gate
 * against fakes without a phone, credentials or a live project.
 */
class AllowlistSync(
    private val auth: AuthGateway,
    private val local: AllowlistRepository,
    private val remote: RemoteAllowlistStore,
    private val snapshot: () -> Map<String, Any> = { local.document().toMap() },
) {
    private data class Request(val uid: String, val generation: Long)

    private data class Written(val uid: String, val document: Map<String, Any>)

    private sealed interface Registration {
        data class Owner(val request: Request) : Registration

        data object Queued : Registration

        data object SignedOut : Registration

        data object Unavailable : Registration
    }

    private sealed interface Step {
        data class Next(val request: Request) : Step

        data object Keep : Step

        data object Stop : Step
    }

    private val lock = Any()
    private var writing = false
    private var pending: Request? = null
    private var generation = 0L
    private var configured = false
    private var registeredUid: String? = null

    fun sync(): SyncResult =
        when (val registration = register()) {
            Registration.Unavailable -> {
                Log.i(TAG, "sync: sign-in unavailable; nothing written")
                SyncResult.SkippedUnavailable
            }
            Registration.SignedOut -> {
                Log.i(TAG, "sync: signed out; nothing written")
                SyncResult.SkippedSignedOut
            }
            Registration.Queued -> SyncResult.Queued
            is Registration.Owner -> runOwner(registration.request)
        }

    /** Reads and registers the account while holding the ordering lock, invalidating old work. */
    private fun register(): Registration =
        synchronized(lock) {
            val nowConfigured = auth.isConfigured()
            val nowUid = if (nowConfigured) auth.currentAccount()?.uid else null
            if (nowConfigured != configured || nowUid != registeredUid) {
                generation++
                configured = nowConfigured
                registeredUid = nowUid
                pending = null
            }
            when {
                !nowConfigured -> Registration.Unavailable
                nowUid == null -> Registration.SignedOut
                writing -> {
                    pending = Request(nowUid, generation)
                    Registration.Queued
                }
                else -> {
                    writing = true
                    Registration.Owner(Request(nowUid, generation))
                }
            }
        }

    private fun runOwner(first: Request): SyncResult {
        var request = first
        var lastWritten: Written? = null
        var result: SyncResult = SyncResult.Failed
        while (true) {
            when (val step = refresh(request)) {
                Step.Stop -> return result
                Step.Keep -> Unit
                is Step.Next -> {
                    request = step.request
                    continue
                }
            }
            // Snapshot outside the lock. A concurrent edit can queue a newer request while this
            // caller is paused here or blocked in remote I/O.
            val document =
                try {
                    snapshot()
                } catch (e: Exception) {
                    Log.w(TAG, "sync: snapshot failed (${e.javaClass.simpleName})")
                    result = SyncResult.Failed
                    val next = finishTurn() ?: return result
                    request = next
                    continue
                }
            when (val step = refresh(request)) {
                Step.Stop -> return result
                Step.Keep -> Unit
                is Step.Next -> {
                    request = step.request
                    continue
                }
            }
            if (lastWritten?.uid != request.uid || lastWritten.document != document) {
                result = write(request.uid, document)
                // A failed attempt must not suppress a queued retry of the same document.
                lastWritten = if (result == SyncResult.Failed) null else Written(request.uid, document)
            }
            val next = finishTurn() ?: return result
            request = next
        }
    }

    /** Takes a newer pending request, or stops when this request's account generation is stale. */
    private fun refresh(request: Request): Step =
        synchronized(lock) {
            val queued = pending
            if (queued != null) {
                pending = null
                if (queued.generation >= request.generation) return Step.Next(queued)
            }
            if (request.generation != generation) {
                writing = false
                pending = null
                Step.Stop
            } else {
                Step.Keep
            }
        }

    /** Hands the write slot to any pending request, or releases it when none is waiting. */
    private fun finishTurn(): Request? =
        synchronized(lock) {
            pending?.also { pending = null } ?: run {
                writing = false
                null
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
