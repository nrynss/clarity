@file:OptIn(PublicPreviewAPI::class)

package app.clarity.android.model

import com.google.firebase.ai.OnDeviceModelOption
import com.google.firebase.ai.type.PublicPreviewAPI

/**
 * What a build may change about the model stage (T5.3d, T5.3e): the whole message's timeout and
 * which on-device model is tried first. A null [onDeviceOption] is `AUTO`, the release behaviour:
 * Nano 4 Fast when the phone has it `AVAILABLE`, else the stable model, and a rejected or failed
 * Nano 4 answer is asked once more of the stable one. Any other option names the first model
 * (`PREVIEW_FAST`, `PREVIEW`) or the only one (`STABLE`), for a same-phone comparison. Release
 * runs with [RELEASE]. The debug build installs its own at process start, from `src/debug/`,
 * before the model or the stage is built ([VerdictModels.settings]); main code never names the
 * debug values.
 */
data class ModelSettings(val timeoutMillis: Long, val onDeviceOption: OnDeviceModelOption?) {
    /** The option's name for log lines: `AUTO` for null (the app's own choice), else the SDK's constant. */
    val optionName: String
        get() = OPTIONS.entries.firstOrNull { it.value == onDeviceOption }?.key ?: AUTO

    companion object {
        const val AUTO = "AUTO"

        /** The release build's settings: [ModelStage.DEFAULT_TIMEOUT_MILLIS] and `AUTO`. */
        val RELEASE = ModelSettings(ModelStage.DEFAULT_TIMEOUT_MILLIS, null)

        private val OPTIONS: Map<String, OnDeviceModelOption?> =
            linkedMapOf(
                AUTO to null,
                "STABLE" to OnDeviceModelOption.STABLE,
                "PREVIEW" to OnDeviceModelOption.PREVIEW,
                "PREVIEW_FAST" to OnDeviceModelOption.PREVIEW_FAST,
            )

        /**
         * The option a name stands for (`AUTO`, `STABLE`, `PREVIEW`, `PREVIEW_FAST`; surrounding
         * whitespace ignored), or [Result.failure] for any other text.
         */
        fun option(name: String): Result<OnDeviceModelOption?> {
            val key = name.trim()
            return if (key in OPTIONS) {
                Result.success(OPTIONS[key])
            } else {
                Result.failure(IllegalArgumentException("not a model option name"))
            }
        }
    }
}
