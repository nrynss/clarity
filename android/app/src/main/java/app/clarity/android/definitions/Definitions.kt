package app.clarity.android.definitions

import android.content.Context
import android.util.Log
import app.clarity.android.R
import app.clarity.android.RemoteConfigGateway
import app.clarity.android.RemoteConfigKeys
import app.clarity.ffi.CompiledDefinitions
import com.google.firebase.FirebaseApp
import com.google.firebase.remoteconfig.FirebaseRemoteConfig
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch

/**
 * The delivery path's Android half, around [DefinitionsProvider]:
 *
 * - `start` loads the bundled pack (`res/raw/definitions_v1.json`, byte-identical to
 *   `definitions/v1.json`) so the app assesses offline from its first message, then
 *   kicks one Remote Config refresh off the main thread. Called once from
 *   `ClarityApp.onCreate`, with or without Firebase; without it only the refresh is
 *   skipped and the bundled pack still runs.
 * - `refresh` fetches Remote Config (the gateway T5.1 already set up: settings,
 *   defaults, `fetchAndActivate`, `BuildConfig.RC_MIN_FETCH_INTERVAL_SECONDS`) and hands
 *   the fetched bytes and version marker to the provider. It is best effort: a fetch
 *   failure is logged and the current pack stays, and nothing here is on the intake
 *   path — [current] is read without blocking, the fetch never delays a verdict.
 *
 * The log carries decisions, lengths and versions only, never pack bytes.
 */
object Definitions {
    private val provider = DefinitionsProvider()

    /** The pack every assessment uses: the bundled pack, or the last valid fetched one. */
    val current: CompiledDefinitions?
        get() = provider.current

    /** The active pack's Remote Config version marker, or [DefinitionsProvider.NO_VERSION]. */
    val activeVersion: Long
        get() = provider.activeVersion

    private var refreshScope: CoroutineScope? = null

    fun start(context: Context, app: FirebaseApp?) {
        val bundled =
            context.resources.openRawResource(R.raw.definitions_v1).use { it.readBytes().decodeToString() }
        provider.adoptBundled(bundled)
        if (app != null) {
            val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
            refreshScope = scope
            scope.launch { refresh(app) }
        }
    }

    /**
     * One fetch-and-apply round. Never throws: a failed fetch (offline, throttled,
     * blocked) keeps the current pack, which is the point of the bundled fallback.
     */
    suspend fun refresh(app: FirebaseApp) {
        try {
            RemoteConfigGateway.fetch(app)
            val config = FirebaseRemoteConfig.getInstance(app)
            provider.onRemoteConfig(
                config.getString(RemoteConfigKeys.DEFINITIONS_PACK),
                config.getLong(RemoteConfigKeys.DEFINITIONS_VERSION),
            )
        } catch (e: Exception) {
            Log.w(DefinitionsProvider.TAG, "DEFINITIONS fetch failed ${e.javaClass.simpleName}; keeping the current pack")
        }
    }
}
