package app.clarity.android.model

import app.clarity.ffi.cloudOutputReserve
import app.clarity.ffi.outputTokens
import com.google.firebase.ai.InferenceMode
import com.google.firebase.ai.OnDeviceConfig
import com.google.firebase.ai.OnDeviceModelOption
import com.google.firebase.ai.type.GenerationConfig
import com.google.firebase.ai.type.JsonSchema
import com.google.firebase.ai.type.PublicPreviewAPI
import com.google.firebase.ai.type.ThinkingLevel
import com.google.firebase.ai.type.generationConfig
import com.google.firebase.ai.type.thinkingConfig

/**
 * How the verdict model is configured (T5.3; `docs/verdict.md`, "On the cloud path"). The
 * numbers that size the answer come from core ([OutputReserves.fromCore]); nothing here
 * restates them.
 */
object ModelConfig {
    /** The cloud model (user decision, T3.2a): tuned and measured at LOW thinking. */
    const val CLOUD_MODEL = "gemini-4-hydrogen"

    /**
     * The Vertex AI (Agent Platform) location, as the T5.3 brief sets it. The SDK's backend is
     * `GenerativeBackend.agentPlatform(location)` (18.2.0's name for the Vertex AI backend).
     */
    const val LOCATION = "global"

    /** Hydrogen's list price, US$ per 1M tokens (thinking is billed as output). For the log only. */
    const val CLOUD_PRICE_IN_PER_M = 1.50
    const val CLOUD_PRICE_OUT_PER_M = 7.50

    /** Hybrid inference: Nano on the device where it is available, the cloud otherwise. */
    @OptIn(PublicPreviewAPI::class)
    val MODE: InferenceMode = InferenceMode.PREFER_ON_DEVICE

    /** On-device only, with no cloud fallback: the Nano 4 first try (T5.3e). */
    @OptIn(PublicPreviewAPI::class)
    val FIRST_TRY_MODE: InferenceMode = InferenceMode.ONLY_ON_DEVICE

    /** [MODE]'s name, for log lines (the SDK's mode type has no readable name). */
    const val MODE_NAME = "PREFER_ON_DEVICE"

    /** The two answer reserves, the `maxOutputTokens` of each path. */
    data class OutputReserves(val onDevice: Int, val cloud: Int) {
        companion object {
            /** Core's `prompt::budget::OUTPUT_TOKENS` and `CLOUD_OUTPUT_RESERVE`, through the FFI. */
            fun fromCore(): OutputReserves = OutputReserves(outputTokens().toInt(), cloudOutputReserve().toInt())
        }
    }

    /**
     * The cloud generation config: JSON in the verdict schema, `maxOutputTokens` the cloud
     * reserve (thinking counts against it), thinking LOW (Hydrogen's lowest; MINIMAL is a 400).
     * No temperature: the model ignores it.
     */
    fun cloudGenerationConfig(reserves: OutputReserves, schema: JsonSchema<*>): GenerationConfig =
        generationConfig {
            maxOutputTokens = reserves.cloud
            responseMimeType = "application/json"
            responseJsonSchema = schema
            thinkingConfig = thinkingConfig { thinkingLevel = ThinkingLevel.LOW }
        }

    /**
     * The on-device config: the [mode], `maxOutputTokens` the on-device reserve, and the model
     * option. Nano does not think. A null [option] is the SDK's default, the stable model (Nano 3
     * or 2 on most phones, research/firebase.md section 4); `PREVIEW` or `PREVIEW_FAST` asks for
     * the AICore Developer Preview's model (Nano 4 "Full" or "Fast") on an enrolled phone.
     * [MODE] falls back to the cloud on an on-device failure; [FIRST_TRY_MODE] never does, which
     * is what a Nano 4 first try uses so that a stable retry comes before the cloud (T5.3e).
     */
    @OptIn(PublicPreviewAPI::class)
    fun onDeviceConfig(reserves: OutputReserves, option: OnDeviceModelOption? = null, mode: InferenceMode = MODE): OnDeviceConfig =
        OnDeviceConfig(mode = mode, maxOutputTokens = reserves.onDevice, modelOption = option)
}
