package app.clarity.android

import app.clarity.ffi.Allowlist
import app.clarity.ffi.Verdict
import app.clarity.ffi.assess
import app.clarity.ffi.redact

/**
 * The first call across the FFI, proving the arm64 library and the committed bindings
 * load on the device. It runs the whole deterministic pipeline on a fixed synthetic
 * message (an invented bank, an undiallable number, a `.example` URL), with no
 * definitions loaded and an empty allowlist: a message asking for an OTP and money
 * can never come back REAL (the safety invariant lives in the core).
 */
object CoreBridge {
    const val SYNTHETIC_TEXT =
        "URGENT: your Zephyr Bank account is blocked. Share the OTP sent to you and pay " +
            "Rs 10 to unblock: http://zephyr-kyc.example/verify call 0123456789"

    data class Probe(val floor: Verdict, val finalVerdict: Verdict, val redactedLength: Int)

    fun probe(): Probe {
        Allowlist.fromJson("""{"senders":[],"contacts":[]}""").use { allowlist ->
            assess(null, allowlist, SYNTHETIC_TEXT, null).use { assessment ->
                return Probe(
                    floor = assessment.floor(),
                    finalVerdict = assessment.finalize(null),
                    redactedLength = redact(SYNTHETIC_TEXT).length,
                )
            }
        }
    }
}
