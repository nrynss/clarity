package app.clarity.android.allowlist

import app.clarity.android.definitions.Definitions
import app.clarity.ffi.Allowlist
import app.clarity.ffi.Reason
import app.clarity.ffi.Stage
import app.clarity.ffi.Verdict
import app.clarity.ffi.assess

/**
 * The T5.5 Done-when proof, run on the device against the real core, with the delivered
 * definitions pack in the call ([Definitions.current], T5.6 — the intake statement
 * exactly): the repository's allowlist makes an allowlisted sender's clean message
 * settle REAL, and removing the sender changes the verdict. Everything here is invented
 * (the synthetic bank of [app.clarity.android.CoreBridge], a clean message, no real
 * contact). The user's document is snapshotted and restored: during the proof the
 * senders are exactly the test header and then none, so the result never depends on
 * what the user curated (a header such as VM-ZEPHBK-S canonicalises to the test header,
 * and the core would still match after the removal). Contacts stay: a contact's number
 * cannot match a header sender, the core matches headers against `senders` only.
 *
 * Routing is core's: an allowlisted sender with no family hit and no risk signal floors
 * REAL, routes NEEDS_MODEL (the model can only raise it, T1.3d), and `finalize(null)` is
 * REAL. Without the sender the same clean message is the benign row: the floor stays REAL
 * but an unknown message the model never checked is ASK.
 */
object AllowlistProof {
    /** The invented bank header (Zephyr Bank, the app's synthetic bank). */
    const val SENDER_HEADER = "ZEPHBK"

    /**
     * The header as a real SMS carries it: a two-letter operator/circle prefix and a
     * category suffix around it, which the core strips before matching.
     */
    const val SENDER_AS_SENT = "AX-ZEPHBK-S"

    /** A clean message: no money, OTP, credentials or urgency; no link; no phone number. */
    const val CLEAN_MESSAGE = "Your March statement is ready. Thank you for banking with Zephyr Bank."

    /** Runs the proof and returns its lines; the last line is PASS or FAIL. */
    fun run(repository: AllowlistRepository): List<String> {
        val lines = mutableListOf<String>()
        var ok = true
        val saved = repository.document()
        try {
            repository.replace(saved.copy(senders = listOf(SENDER_HEADER)))
            ok = assessLine(
                repository,
                "with $SENDER_AS_SENT allowlisted",
                expectMatched = true,
                expectFloor = Verdict.REAL,
                expectStage = Stage.NEEDS_MODEL,
                expectReason = Reason.ALLOWLISTED,
                expectFinal = Verdict.REAL,
                lines = lines,
            ) && ok
            repository.replace(saved.copy(senders = emptyList()))
            ok = assessLine(
                repository,
                "with the sender removed",
                expectMatched = false,
                expectFloor = Verdict.REAL,
                expectStage = Stage.NEEDS_MODEL,
                expectReason = Reason.BENIGN,
                expectFinal = Verdict.ASK,
                lines = lines,
            ) && ok
        } finally {
            repository.replace(saved)
        }
        lines += if (ok) {
            "proof: PASS — the allowlisted sender settles REAL; removing it changes the verdict (REAL to ASK)"
        } else {
            "proof: FAIL — a line above is not ok"
        }
        return lines
    }

    /** One assessment against the repository's current allowlist; appends its line, returns whether it held. */
    private fun assessLine(
        repository: AllowlistRepository,
        what: String,
        expectMatched: Boolean,
        expectFloor: Verdict,
        expectStage: Stage,
        expectReason: Reason,
        expectFinal: Verdict,
        lines: MutableList<String>,
    ): Boolean {
        Allowlist.fromJson(repository.coreJson()).use { allowlist ->
            assess(Definitions.current, allowlist, CLEAN_MESSAGE, SENDER_AS_SENT).use { a ->
                val matched = a.allowlisted() != null
                val ok =
                    matched == expectMatched &&
                        a.floor() == expectFloor &&
                        a.stage() == expectStage &&
                        a.reason() == expectReason &&
                        a.finalize(null) == expectFinal
                lines +=
                    "proof: $what — floor=${a.floor()} stage=${a.stage()} reason=${a.reason()} " +
                        "matched=${if (matched) "yes" else "no"} final=${a.finalize(null)} ${if (ok) "ok" else "NOT ok"}"
                return ok
            }
        }
    }
}
