package app.clarity.android

import app.clarity.android.model.ModelConfig
import app.clarity.android.model.VerdictModels
import com.google.firebase.FirebaseApp

/**
 * The AI Logic probe, moved to the verdict model (T5.3): it builds the real hybrid model
 * (Vertex AI backend at [ModelConfig.LOCATION], [ModelConfig.CLOUD_MODEL], PREFER_ON_DEVICE,
 * core's reserves and schema) and runs its on-device check (status, download, warm-up). It
 * sends no prompt and spends nothing: T5.1's one-off cloud "Reply OK" call is retired, since
 * the verdict call itself now proves the cloud path. Only ever started on request
 * (MainActivity, debug builds).
 */
object AiLogicProbe {
    data class Outcome(val onDevice: String, val reserves: ModelConfig.OutputReserves)

    suspend fun run(app: FirebaseApp): Outcome {
        VerdictModels.forApp(app)
        return Outcome(onDevice = VerdictModels.prepare(), reserves = ModelConfig.OutputReserves.fromCore())
    }
}
