package app.clarity.android.definitions

import android.content.Context
import android.util.Log
import app.clarity.android.R
import app.clarity.android.RemoteConfigGateway
import app.clarity.android.RemoteConfigKeys
import app.clarity.android.RemoteConfigOutcome
import app.clarity.ffi.CompiledDefinitions
import com.google.firebase.FirebaseApp
import com.google.firebase.remoteconfig.FirebaseRemoteConfig
import kotlin.coroutines.cancellation.CancellationException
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
 *   the activated bytes and version marker to the provider. It is best effort: a failed
 *   fetch is logged and the pack Remote Config activated on an earlier run is still
 *   applied, so an offline start does not drop it; nothing here is on the intake path —
 *   [current] is read without blocking, the fetch never delays a verdict.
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
     * blocked) still applies the pack Remote Config has already activated, which is what
     * lets an offline start keep it; a read that fails keeps the current pack.
     */
    suspend fun refresh(app: FirebaseApp): RefreshRound =
        DefinitionsRefresher(provider).refresh(
            fetch = { RemoteConfigGateway.fetch(app) },
            read = {
                val config = FirebaseRemoteConfig.getInstance(app)
                config.getString(RemoteConfigKeys.DEFINITIONS_PACK) to config.getLong(RemoteConfigKeys.DEFINITIONS_VERSION)
            },
        )
}

/**
 * When a live process asks Remote Config for a fresh definitions pack. The two foreground
 * events that ask are the first open of a local day (any Clarity screen) and a tap on the
 * reminder; every other open reuses the pack already in memory. Without this, a process kept
 * alive by the helper's notification listener would keep the pack it started with for as long
 * as it lives.
 */
object DefinitionsRefresh {
    fun wanted(firstOpenOfDay: Boolean, fromReminder: Boolean): Boolean = firstOpenOfDay || fromReminder
}

/**
 * What one refresh round did: the fetch's own outcome (null when it failed), the failure's
 * class name when it did, and the provider's decision on the activated pack. The fetch
 * outcome is what the start-up check reports; [pack] is what the engine now runs.
 */
data class RefreshRound(
    val fetch: RemoteConfigOutcome?,
    val fetchFailure: String?,
    val pack: PackOutcome?,
)

/**
 * One fetch-and-apply round, with Remote Config behind two lambdas so the JVM tests can
 * exercise it without Firebase. The pack that is applied is whatever Remote Config has
 * activated after the fetch attempt, not necessarily what the fetch just returned.
 */
class DefinitionsRefresher(
    private val provider: DefinitionsProvider,
    private val log: (priority: Int, message: String) -> Unit = { priority, message ->
        Log.println(priority, DefinitionsProvider.TAG, message)
    },
) {
    /**
     * Fetch, then apply the activated pack. A failed fetch (offline, throttled, blocked) is
     * logged and the round still reads Remote Config's activated values: a fetch failing
     * offline must not drop the pack an earlier run adopted. Only a real cancellation
     * leaves the round early; a read that fails keeps the current pack.
     */
    suspend fun refresh(fetch: suspend () -> RemoteConfigOutcome, read: suspend () -> Pair<String, Long>): RefreshRound {
        var outcome: RemoteConfigOutcome? = null
        var failure: String? = null
        try {
            outcome = fetch()
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            failure = e.javaClass.simpleName
            log(Log.WARN, "DEFINITIONS fetch failed $failure; applying what is already activated")
        }
        val pack =
            try {
                val (bytes, version) = read()
                provider.onRemoteConfig(bytes, version)
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                log(Log.WARN, "DEFINITIONS apply failed ${e.javaClass.simpleName}; keeping the current pack")
                null
            }
        return RefreshRound(outcome, failure, pack)
    }
}
