package app.clarity.android.definitions

import android.util.Log
import app.clarity.ffi.CompiledDefinitions

/** What one delivered pack did. Carries decisions, lengths and reasons only, never the pack. */
data class PackOutcome(
    val decision: Decision,
    val version: Long,
    val packLength: Int,
    val reason: String,
)

enum class Decision {
    /** Validated and compiled; now the pack every assessment uses. */
    ADOPTED,

    /** The loader rejected it; the current pack (if any) is kept. */
    REJECTED,

    /** Remote Config names a version already active: no re-validation, no swap. */
    SKIPPED_ACTIVE,

    /** The pack's own `version` is lower than the current pack's: no downgrade. */
    SKIPPED_OLDER,

    /** Remote Config carries no pack (its default): the current pack stays. */
    EMPTY,
}

/**
 * The app's definitions: the bundled pack as the offline fallback, and the pack Remote
 * Config delivers (T0.4's recommendation: one JSON parameter plus a version marker),
 * validated by the same core loader the lab gate uses (`CompiledDefinitions.fromJson`
 * rejects exactly what the lab gate rejects — a file the lab would not ship can never
 * load here). A pack that fails validation is ignored and the current one kept; a
 * rejection is logged, with lengths and versions only, never pack bytes.
 *
 * [RemoteConfigKeys.DEFINITIONS_VERSION] gates re-validation: a version already active
 * here is skipped without loading it again, so a fetch never pays for the pack it
 * already runs. The version marker tracks what Remote Config delivered; the bundled
 * pack carries none, so the first delivery of a version is always validated and
 * adopted (even when its bytes equal the bundled ones).
 *
 * A fetched pack is also refused when its own `version` is lower than the current pack's
 * own version, so an older activated pack cannot replace a newer bundled one after an
 * app update. The two versions are different numbers: the marker can name a delivery
 * while the pack names what it contains, and the pack's own version is what a report
 * records. The app cannot load the core library in the JVM tests, so the comparison
 * takes a [versionOf] seam (production: `CompiledDefinitions.version`).
 *
 * Both `adoptBundled` and `onRemoteConfig` are serialized: start-up, the first open of a
 * day, a reminder tap and the home screen's check can ask for a refresh at once, and
 * whichever round applies last must still be the newest pack (a late older round is
 * refused by the same lower-version rule).
 *
 * The seams ([load], [log], [versionOf]) exist for the JVM unit tests, which cannot load
 * the core library; the production values are the FFI constructor, `android.util.Log` and
 * `CompiledDefinitions.version`. The tests' fakes throw the same exception kinds the live
 * loader throws (`ClarityFfiException.Json` for bytes that are not JSON,
 * `ClarityFfiException.Invalid` for a pack that breaks a validation rule), so the
 * provider's handling path is the live one.
 *
 * Both entry points are synchronized, while [current] and [activeVersion] are volatile so
 * an assessment reads the live pack without blocking on a refresh; a refresh swaps the
 * pack wholesale. The replaced pack is only dropped (its Rust side is reference-counted
 * across the FFI; the cleaner frees what is no longer referenced), never closed under a
 * running assessment.
 */
class DefinitionsProvider(
    private val load: (String) -> CompiledDefinitions = { json -> CompiledDefinitions.fromJson(json) },
    private val log: (priority: Int, message: String) -> Unit = { priority, message ->
        Log.println(priority, TAG, message)
    },
    private val versionOf: (CompiledDefinitions) -> Long = { defs -> defs.version().toLong() },
) {
    /** The pack every `assess` call gets: bundled, or the last valid fetched one. */
    @Volatile
    var current: CompiledDefinitions? = null
        private set

    /** The Remote Config version marker of the pack in use, when it came from a fetch. */
    @Volatile
    var activeVersion: Long = NO_VERSION
        private set

    /** The current pack's own `version`, or null when no pack is loaded. */
    @Volatile
    private var currentPackVersion: Long? = null

    /**
     * Adopt the bundled pack (the app's fallback, loaded once at start-up). A bundled
     * pack that fails validation leaves [current] empty: the engine then assesses with
     * no definitions, exactly as before delivery existed, until a fetch succeeds.
     */
    @Synchronized
    fun adoptBundled(json: String): PackOutcome =
        try {
            val defs = load(json)
            swap(defs, NO_VERSION, versionOf(defs))
            outcome(Decision.ADOPTED, NO_VERSION, json.length, "bundled pack active")
        } catch (e: Throwable) {
            outcome(Decision.REJECTED, NO_VERSION, json.length, "${causeLine(e)}; no pack until a fetch succeeds")
        }

    /**
     * Apply one Remote Config read: the fetched pack bytes and [RemoteConfigKeys.DEFINITIONS_VERSION]'s
     * marker. An empty pack is Remote Config's "keep what you have". A version already
     * active is skipped. Anything else is validated; a pack whose own `version` is lower
     * than the current pack's is refused (no downgrade), and a valid pack that is equal
     * or newer replaces the current one. A rejected pack is logged and the current pack
     * stays.
     *
     * Serialized with [adoptBundled], so a late round from a slower read cannot replace
     * a newer pack another round just adopted: it is refused by the same rule.
     */
    @Synchronized
    fun onRemoteConfig(pack: String, version: Long): PackOutcome =
        when {
            pack.isEmpty() -> outcome(Decision.EMPTY, version, 0, "remote pack empty; keeping the current pack")
            version == activeVersion ->
                outcome(Decision.SKIPPED_ACTIVE, version, pack.length, "version $version already active; re-validation skipped")
            else ->
                try {
                    val defs = load(pack)
                    val incoming = versionOf(defs)
                    val held = currentPackVersion
                    if (held != null && incoming < held) {
                        outcome(
                            Decision.SKIPPED_OLDER,
                            version,
                            pack.length,
                            "own version $incoming is older than the current $held; keeping the current pack",
                        )
                    } else {
                        swap(defs, version, incoming)
                        outcome(Decision.ADOPTED, version, pack.length, "fetched pack active")
                    }
                } catch (e: Throwable) {
                    outcome(Decision.REJECTED, version, pack.length, "${causeLine(e)}; keeping the current pack")
                }
        }

    private fun swap(defs: CompiledDefinitions, version: Long, packVersion: Long) {
        current = defs
        activeVersion = version
        currentPackVersion = packVersion
    }

    private fun outcome(decision: Decision, version: Long, packLength: Int, reason: String): PackOutcome {
        val priority =
            when (decision) {
                Decision.REJECTED -> Log.WARN
                else -> Log.INFO
            }
        val prefix =
            when (decision) {
                Decision.ADOPTED ->
                    if (version == NO_VERSION) "DEFINITIONS bundled adopted" else "DEFINITIONS adopted version=$version"
                Decision.REJECTED ->
                    if (version == NO_VERSION) "DEFINITIONS bundled rejected" else "DEFINITIONS rejected version=$version"
                Decision.SKIPPED_ACTIVE -> "DEFINITIONS version=$version already active"
                Decision.SKIPPED_OLDER -> "DEFINITIONS version=$version older; no downgrade"
                Decision.EMPTY -> "DEFINITIONS remote pack empty"
            }
        log(priority, "$prefix len=$packLength $reason")
        return PackOutcome(decision, version, packLength, reason)
    }

    /**
     * One bounded, single-line reason for a log entry: the exception kind and its
     * message's first line (the loader's validation issues name rules and family ids,
     * never user data, and never more than this slice).
     */
    private fun causeLine(e: Throwable): String =
        "${e.javaClass.simpleName} ${e.message.orEmpty().lineSequence().firstOrNull().orEmpty()}".take(200).trim()

    companion object {
        const val TAG = "ClarityDefs"

        /** No Remote Config version marker is active (the bundled pack, or nothing). */
        const val NO_VERSION = 0L
    }
}
