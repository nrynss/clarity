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
 * work. The document comparison happens before the final locks. The linearization point is the
 * final generation/pending check under the transition lock plus the state lock: a transition
 * that starts during the comparison wins, while one that starts after that locked check loses
 * to the committed write. Ordinary same-account edits still queue without waiting on remote
 * I/O. This class has no Firebase SDK dependency, so JVM tests pin the ordering and gate
 * against fakes without a phone, credentials or a live project.
 */
class AllowlistSync(
    private val auth: AuthGateway,
    private val local: AllowlistRepository,
    private val remote: RemoteAllowlistStore,
    private val snapshot: () -> Map<String, Any> = { local.document().toMap() },
    private val afterComparison: () -> Unit = {},
    private val onTransitionDetected: () -> Unit = {},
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

    private sealed interface Attempt {
        data class Done(val result: SyncResult?) : Attempt

        data class Next(val request: Request) : Attempt

        data object Stop : Attempt
    }

    private val lock = Any()
    private val transitionLock = Any()

    /** Raised before a transition waits for [transitionLock]; checked before starting a write. */
    @Volatile
    private var pendingTransitions = 0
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

    /** Reads and registers the account under the ordering lock; transitions serialize with writes. */
    private fun register(): Registration {
        synchronized(lock) {
            val nowConfigured = auth.isConfigured()
            val nowUid = if (nowConfigured) auth.currentAccount()?.uid else null
            if (nowConfigured == configured && nowUid == registeredUid) return registerLocked(nowConfigured, nowUid)
            pendingTransitions++
        }
        onTransitionDetected()
        // Account/sign-out transitions wait for a write that already passed its final check.
        synchronized(transitionLock) {
            synchronized(lock) {
                val nowConfigured = auth.isConfigured()
                val nowUid = if (nowConfigured) auth.currentAccount()?.uid else null
                try {
                    if (nowConfigured != configured || nowUid != registeredUid) {
                        generation++
                        configured = nowConfigured
                        registeredUid = nowUid
                        pending = null
                    }
                    return registerLocked(nowConfigured, nowUid)
                } finally {
                    pendingTransitions--
                }
            }
        }
    }

    /** Registration under [lock], with no invalidation: the caller has already handled a transition. */
    private fun registerLocked(nowConfigured: Boolean, nowUid: String?): Registration =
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
            when (val attempt = writeIfCurrent(request, document, lastWritten)) {
                Attempt.Stop -> return result
                is Attempt.Next -> {
                    request = attempt.request
                    continue
                }
                is Attempt.Done -> {
                    attempt.result?.let { written ->
                        result = written
                        // A failed attempt must not suppress a queued retry of the same document.
                        lastWritten = if (written == SyncResult.Failed) null else Written(request.uid, document)
                    }
                }
            }
            val next = finishTurn() ?: return result
            request = next
        }
    }

    /**
     * Holds the transition lock across the final generation check and this one write. Sign-out
     * and account changes take the same lock before invalidating, closing the check-to-write gap.
     */
    private fun writeIfCurrent(request: Request, document: Map<String, Any>, lastWritten: Written?): Attempt {
        // Comparison is deliberately outside the final locks: a transition started during this
        // comparison raises pendingTransitions and wins at the locked decision below.
        val unchanged = lastWritten?.uid == request.uid && lastWritten.document == document
        afterComparison()
        return synchronized(transitionLock) {
            val step =
                synchronized(lock) {
                    when (val current = refreshLocked(request)) {
                        Step.Keep ->
                            if (pendingTransitions > 0) {
                                writing = false
                                pending = null
                                Step.Stop
                            } else {
                                current
                            }
                        else -> current
                    }
                }
            when (step) {
                Step.Stop -> Attempt.Stop
                is Step.Next -> Attempt.Next(step.request)
                Step.Keep ->
                    if (unchanged) {
                        Attempt.Done(null)
                    } else {
                        Attempt.Done(write(request.uid, document))
                    }
            }
        }
    }

    /** Takes a newer pending request, or stops when this request's account generation is stale. */
    private fun refresh(request: Request): Step = synchronized(lock) { refreshLocked(request) }

    /** [refresh] with [lock] already held. */
    private fun refreshLocked(request: Request): Step {
        val queued = pending
        if (queued != null) {
            pending = null
            if (queued.generation >= request.generation) return Step.Next(queued)
        }
        return if (request.generation != generation) {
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
