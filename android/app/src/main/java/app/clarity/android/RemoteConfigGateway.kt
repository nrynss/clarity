package app.clarity.android

import com.google.firebase.FirebaseApp
import com.google.firebase.remoteconfig.FirebaseRemoteConfig
import com.google.firebase.remoteconfig.FirebaseRemoteConfigSettings
import kotlinx.coroutines.tasks.await

/** What one Remote Config fetch did. Carries lengths and numbers only, never the pack. */
data class RemoteConfigOutcome(
    val activated: Boolean,
    val lastFetchStatus: Int,
    val definitionsVersion: Long,
    val packLength: Int,
)

object RemoteConfigGateway {
    suspend fun fetch(app: FirebaseApp): RemoteConfigOutcome {
        val config = FirebaseRemoteConfig.getInstance(app)
        config.setConfigSettingsAsync(
            FirebaseRemoteConfigSettings.Builder()
                .setMinimumFetchIntervalInSeconds(BuildConfig.RC_MIN_FETCH_INTERVAL_SECONDS)
                .build(),
        ).await()
        config.setDefaultsAsync(RemoteConfigKeys.defaults).await()
        val activated = config.fetchAndActivate().await()
        return RemoteConfigOutcome(
            activated = activated,
            lastFetchStatus = config.info.lastFetchStatus,
            definitionsVersion = config.getLong(RemoteConfigKeys.DEFINITIONS_VERSION),
            packLength = config.getString(RemoteConfigKeys.DEFINITIONS_PACK).length,
        )
    }
}
