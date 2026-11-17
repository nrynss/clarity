package app.clarity.android.allowlist

import android.content.Context

/**
 * Where the allowlist document (T5.5) lives: one JSON string, written whole. The app keeps
 * it in a private SharedPreferences store; tests use an in-memory fake. This interface is
 * local only and never blocks on a network: the T5.5a Firestore sync reads the repository's
 * current document and writes it separately, gated on the signed-in state.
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
