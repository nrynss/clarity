package app.clarity.android.verdict

import android.content.Context
import app.clarity.android.R
import app.clarity.android.RemoteConfigKeys
import app.clarity.android.definitions.Definitions
import app.clarity.android.definitions.DefinitionsProvider
import app.clarity.android.intake.BUNDLED_DEFINITIONS_VERSION
import com.google.firebase.FirebaseApp
import com.google.firebase.remoteconfig.FirebaseRemoteConfig
import kotlinx.serialization.SerializationException
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive

/** What the screen says about a matched family, in one language: its name, the one-line explanation and what to do. */
data class FamilyText(val name: String, val explanation: String, val action: String = "")

/**
 * The family names, explanations and actions, read from a definitions pack (`families[].name`,
 * `families[].explanation`, `families[].action`, per language). The core's `Hit` carries only the family id, so
 * the screen looks the words up here. Display only: nothing here decides a verdict.
 */
class FamilyCatalog(private val families: Map<String, Map<String, FamilyText>>) {
    /** The family's words in [lang], else in English, else null (the screen then shows no name). */
    fun lookup(id: String, lang: String): FamilyText? = families[id]?.let { it[lang] ?: it[ENGLISH] }

    val size: Int
        get() = families.size

    companion object {
        const val ENGLISH = "en"
        val EMPTY = FamilyCatalog(emptyMap())

        /** Parses a pack; anything malformed reads as an empty catalog, and a family without words is left out. */
        fun parse(pack: String?): FamilyCatalog {
            if (pack.isNullOrBlank()) return EMPTY
            return try {
                val root = Json.parseToJsonElement(pack) as? JsonObject ?: return EMPTY
                val list = root["families"] as? JsonArray ?: return EMPTY
                val out = mutableMapOf<String, Map<String, FamilyText>>()
                for (entry in list) {
                    val family = entry as? JsonObject ?: continue
                    val id = (family["id"] as? JsonPrimitive)?.takeIf { it.isString }?.content ?: continue
                    val names = family["name"] as? JsonObject ?: continue
                    val explanations = family["explanation"] as? JsonObject
                    val actions = family["action"] as? JsonObject
                    val byLang = mutableMapOf<String, FamilyText>()
                    for ((lang, name) in names) {
                        val n = (name as? JsonPrimitive)?.takeIf { it.isString }?.content?.trim().orEmpty()
                        if (n.isEmpty()) continue
                        val e = (explanations?.get(lang) as? JsonPrimitive)?.takeIf { it.isString }?.content?.trim().orEmpty()
                        val a = (actions?.get(lang) as? JsonPrimitive)?.takeIf { it.isString }?.content?.trim().orEmpty()
                        byLang[lang] = FamilyText(n, e, a)
                    }
                    if (byLang.isNotEmpty()) out[id] = byLang
                }
                FamilyCatalog(out)
            } catch (_: IllegalArgumentException) {
                EMPTY
            } catch (_: SerializationException) {
                EMPTY
            }
        }
    }
}

/**
 * The app's catalog for the pack the engine is running: the fetched pack when T5.6 adopted one
 * (Remote Config still holds the bytes under the same version marker), else the bundled pack.
 * Read once per process and again when the loaded pack's own version changes: the cache key is
 * that version ([BUNDLED_DEFINITIONS_VERSION] only when no pack is loaded), never the Remote
 * Config marker, so a marker/pack divergence cannot leave a stale catalog on screen.
 */
object Families {
    @Volatile
    private var cached: Pair<Long, FamilyCatalog>? = null

    fun current(context: Context): FamilyCatalog {
        val version = packVersion()
        cached?.let { (v, catalog) -> if (v == version) return catalog }
        val catalog = fetched(context) ?: bundled(context)
        cached = version to catalog
        return catalog
    }

    /** The loaded pack's own version, as the engine's report records it; the bundled version when no pack is loaded. */
    private fun packVersion(): Long =
        Definitions.current?.version()?.toLong() ?: BUNDLED_DEFINITIONS_VERSION

    private fun fetched(context: Context): FamilyCatalog? {
        if (Definitions.activeVersion == DefinitionsProvider.NO_VERSION) return null
        val app = FirebaseApp.getApps(context).firstOrNull() ?: return null
        val config = FirebaseRemoteConfig.getInstance(app)
        if (config.getLong(RemoteConfigKeys.DEFINITIONS_VERSION) != Definitions.activeVersion) return null
        return FamilyCatalog.parse(config.getString(RemoteConfigKeys.DEFINITIONS_PACK)).takeIf { it.size > 0 }
    }

    private fun bundled(context: Context): FamilyCatalog =
        FamilyCatalog.parse(
            context.resources.openRawResource(R.raw.definitions_v1).use { it.readBytes().decodeToString() },
        )
}
