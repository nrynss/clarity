@file:OptIn(PublicPreviewAPI::class)

package app.clarity.android.model

import com.google.firebase.ai.OnDeviceModelOption
import com.google.firebase.ai.type.PublicPreviewAPI

/**
 * What a build may change about the model stage (T5.3d): the call's timeout and the on-device
 * model option. Release runs with [RELEASE] (30 s and the SDK's default, stable model). The
 * debug build installs its own at process start, from `src/debug/`, before the model or the
 * stage is built ([VerdictModels.settings]); main code never names the debug values.
 */
data class ModelSettings(val timeoutMillis: Long, val onDeviceOption: OnDeviceModelOption?) {
    /** The option's name for log lines: `DEFAULT` for null (the SDK's choice), else the SDK's constant. */
    val optionName: String
        get() = OPTIONS.entries.firstOrNull { it.value == onDeviceOption }?.key ?: DEFAULT

    companion object {
        const val DEFAULT = "DEFAULT"

        /** The release build's settings: [ModelStage.DEFAULT_TIMEOUT_MILLIS] and the SDK's default model. */
        val RELEASE = ModelSettings(ModelStage.DEFAULT_TIMEOUT_MILLIS, null)

        private val OPTIONS: Map<String, OnDeviceModelOption?> =
            linkedMapOf(
                DEFAULT to null,
                "STABLE" to OnDeviceModelOption.STABLE,
                "PREVIEW" to OnDeviceModelOption.PREVIEW,
                "PREVIEW_FAST" to OnDeviceModelOption.PREVIEW_FAST,
            )

        /**
         * The option a name stands for (`DEFAULT`, `STABLE`, `PREVIEW`, `PREVIEW_FAST`; surrounding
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
