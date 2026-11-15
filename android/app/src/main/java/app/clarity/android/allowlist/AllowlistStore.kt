package app.clarity.android.allowlist

import android.content.Context

/**
 * Where the allowlist document (T5.5) lives: one JSON string, written whole. The app keeps
 * it in a private SharedPreferences store; tests use an in-memory fake. Firestore sync
 * under the signed-in account is a recorded handoff: no auth exists in the app yet, so the
 * allowlist is local only, and nothing here blocks on a network.
 */
interface AllowlistStore {
    /** The stored document, or null when there is none yet. */
    fun load(): String?

    /** Replaces the stored document. */
    fun save(document: String)
}

/** The app's store: a private SharedPreferences file, one key, synchronous writes. */
class SharedPrefsAllowlistStore(context: Context) : AllowlistStore {
    private val prefs = context.applicationContext.getSharedPreferences(STORE_NAME, Context.MODE_PRIVATE)

    override fun load(): String? = prefs.getString(KEY, null)

    override fun save(document: String) {
        prefs.edit().putString(KEY, document).commit()
    }

    companion object {
        const val STORE_NAME = "clarity_allowlist"
        const val KEY = "document"
    }
}
