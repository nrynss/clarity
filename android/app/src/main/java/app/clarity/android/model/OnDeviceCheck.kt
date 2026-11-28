package app.clarity.android.model

import com.google.firebase.ai.OnDeviceModelStatus
import com.google.firebase.ai.type.PublicPreviewAPI

/**
 * What the start-up model check (the `CHECK first=… fast_status=… stable_status=…` line) found
 * about the two on-device models, for the waiting screen to say where the check runs (T5.11).
 * It is read only: nothing routes on it, and the model stage chooses its path as before.
 */
enum class OnDeviceCheck {
    /** The check has not run yet, could not read a status, or a model is still downloading. */
    UNKNOWN,

    /** At least one on-device model is `AVAILABLE`. */
    AVAILABLE,

    /** Both on-device models are `UNAVAILABLE`: the check goes to the cloud model. */
    UNAVAILABLE,
    ;

    companion object {
        /**
         * From the two statuses the check logs. A null status is one the check could not read
         * (a timeout or an error), except for a build with no Nano 4 extension at all, where
         * [fastMissing] says the fast model is simply not there.
         */
        @OptIn(PublicPreviewAPI::class)
        fun of(fast: OnDeviceModelStatus?, stable: OnDeviceModelStatus?, fastMissing: Boolean = false): OnDeviceCheck {
            val fastOff = fastMissing || fast == OnDeviceModelStatus.UNAVAILABLE
            return when {
                fast == OnDeviceModelStatus.AVAILABLE || stable == OnDeviceModelStatus.AVAILABLE -> AVAILABLE
                fastOff && stable == OnDeviceModelStatus.UNAVAILABLE -> UNAVAILABLE
                else -> UNKNOWN
            }
        }
    }
}
