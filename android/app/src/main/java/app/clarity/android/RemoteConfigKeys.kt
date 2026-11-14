package app.clarity.android

/**
 * Remote Config parameter names and in-app defaults. T5.6 owns the delivery itself;
 * this fixes the shape it plugs into.
 *
 * One JSON parameter carries the whole definitions pack and a second the version
 * (research/firebase.md section 6: even the worst-case three-language pack is about a
 * third of the project-wide 1,000,000-character budget).
 */
object RemoteConfigKeys {
    /** The whole definitions pack as one JSON string; empty means "keep the bundled pack". */
    const val DEFINITIONS_PACK = "definitions_pack"

    /** The pack's version number, so the app can compare without parsing the pack. */
    const val DEFINITIONS_VERSION = "definitions_version"

    /** Defaults used until a fetch succeeds, and offline: nothing newer than the bundled pack. */
    val defaults: Map<String, Any> =
        mapOf(
            DEFINITIONS_PACK to "",
            DEFINITIONS_VERSION to 0L,
        )
}
