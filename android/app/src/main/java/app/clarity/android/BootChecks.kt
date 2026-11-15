package app.clarity.android

import android.util.Log
import app.clarity.android.model.ModelConfig
import com.google.firebase.FirebaseApp
import com.google.firebase.appcheck.FirebaseAppCheck
import kotlinx.coroutines.tasks.await

/**
 * The start-up self-checks T5.1 uses as evidence: each writes one PASS or FAIL line to
 * logcat under [TAG] and returns it for the screen. Lines carry statuses and lengths
 * only: never a token, a key or a pack.
 */
object BootChecks {
    const val TAG = "ClarityBoot"

    private fun report(ok: Boolean, name: String, detail: String): String {
        val line = "${if (ok) "PASS" else "FAIL"} $name: $detail"
        if (ok) Log.i(TAG, line) else Log.e(TAG, line)
        return line
    }

    fun bridge(): String =
        try {
            val p = CoreBridge.probe()
            // The synthetic message asks for an OTP and money: the floor and the final
            // verdict must both be short of REAL.
            val ok = p.floor.name != "REAL" && p.finalVerdict.name != "REAL"
            report(ok, "core-bridge", "floor=${p.floor} final=${p.finalVerdict} redacted_len=${p.redactedLength}")
        } catch (e: Throwable) {
            report(false, "core-bridge", e.javaClass.simpleName)
        }

    /** Fetches an App Check token and reports that one arrived, never its value. */
    suspend fun appCheck(app: FirebaseApp): String =
        try {
            val token = FirebaseAppCheck.getInstance(app).getAppCheckToken(false).await()
            report(token.token.isNotEmpty(), "app-check", "token fetched provider=${AppAttestation.PROVIDER} length=${token.token.length}")
        } catch (e: Throwable) {
            report(false, "app-check", "${e.javaClass.simpleName}: ${e.message?.take(120)}")
        }

    suspend fun remoteConfig(app: FirebaseApp): String =
        try {
            val o = RemoteConfigGateway.fetch(app)
            report(
                true,
                "remote-config",
                "fetch ok activated=${o.activated} status=${o.lastFetchStatus} " +
                    "definitions_version=${o.definitionsVersion} pack_len=${o.packLength}",
            )
        } catch (e: Throwable) {
            report(false, "remote-config", "${e.javaClass.simpleName}: ${e.message?.take(120)}")
        }

    suspend fun aiLogic(app: FirebaseApp): String =
        try {
            val o = AiLogicProbe.run(app)
            report(
                true,
                "ai-logic",
                "backend=vertex(agent-platform) location=${ModelConfig.LOCATION} model=${ModelConfig.CLOUD_MODEL} " +
                    "mode=${ModelConfig.MODE_NAME} max_output cloud=${o.reserves.cloud} device=${o.reserves.onDevice} ${o.onDevice}",
            )
        } catch (e: Throwable) {
            report(false, "ai-logic", "${e.javaClass.simpleName}: ${e.message?.take(160)}")
        }

    fun firebaseStatus(app: FirebaseApp?): String =
        report(app != null, "firebase-init", if (app != null) "default app initialised" else "no client values in this build")
}
