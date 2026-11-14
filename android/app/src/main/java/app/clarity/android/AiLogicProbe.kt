package app.clarity.android

import com.google.firebase.FirebaseApp
import com.google.firebase.ai.InferenceMode
import com.google.firebase.ai.OnDeviceConfig
import com.google.firebase.ai.ai
import com.google.firebase.ai.type.GenerativeBackend
import com.google.firebase.ai.type.PublicPreviewAPI
import com.google.firebase.Firebase

/**
 * One tiny Firebase AI Logic call, to confirm the Gemini Developer API provider answers
 * for this project and App Check lets the request through. Not the verdict call (T5.3
 * owns that, with the prompt from core): a fixed three-word prompt, cloud only, no user
 * text. Only ever started on request (MainActivity, debug builds).
 */
object AiLogicProbe {
    /** The cloud model named by research/firebase.md section 7 (free-tier Flash-Lite). */
    const val CLOUD_MODEL = "gemini-3.5-flash-lite"
    const val PROMPT = "Reply OK"

    data class Outcome(val inferenceSource: String, val reply: String)

    @OptIn(PublicPreviewAPI::class)
    suspend fun run(app: FirebaseApp): Outcome {
        val model =
            Firebase.ai(app, GenerativeBackend.googleAI()).generativeModel(
                CLOUD_MODEL,
                onDeviceConfig = OnDeviceConfig(mode = InferenceMode.ONLY_IN_CLOUD),
            )
        val response = model.generateContent(PROMPT)
        return Outcome(
            inferenceSource = response.inferenceSource.toString(),
            reply = response.text.orEmpty().trim().take(40),
        )
    }
}
