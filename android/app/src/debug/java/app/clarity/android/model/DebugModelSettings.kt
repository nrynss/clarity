@file:OptIn(PublicPreviewAPI::class)

package app.clarity.android.model

import android.content.ContentProvider
import android.content.ContentValues
import android.database.Cursor
import android.net.Uri
import android.util.Log
import com.google.firebase.ai.type.PublicPreviewAPI
import java.io.File

/**
 * Debug builds only (T5.3d): the model stage's settings for an on-device run on Gemini Nano 4.
 *
 * - The timeout is [TIMEOUT_MILLIS], 300 s instead of release's 30 s, so a run on a phone whose
 *   preview model runs on the CPU measures how long an answer takes instead of cutting it off.
 * - The on-device model option is [DEFAULT_OPTION], `PREVIEW_FAST` (Nano 4 "Fast" on a phone
 *   enrolled in the AICore Developer Preview; `PREVIEW` is Nano 4 "Full", `STABLE` Nano 3 or 2).
 *   On the enrolled Pixel 9 Pro (T5.3d) Fast was `AVAILABLE` while Full was still
 *   `DOWNLOADING`, and a download never ends offline, so Fast is the one a run can use. A same-phone
 *   comparison can pick another one, without a rebuild, by writing its name (`DEFAULT`,
 *   `STABLE`, `PREVIEW`, `PREVIEW_FAST`) to `files/model-option` in the app's private storage
 *   (android/README.md) and restarting the app. Unreadable text is ignored, with a log line.
 *
 * Release builds have none of this: [ModelSettings.RELEASE].
 */
object DebugModelSettings {
    const val TAG = "ClarityModel"
    const val TIMEOUT_MILLIS = 300_000L
    const val DEFAULT_OPTION = "PREVIEW_FAST"
    const val OPTION_FILE = "model-option"

    /** The settings for this process: the option file's choice if it holds a valid name, else [DEFAULT_OPTION]. */
    fun read(files: File): ModelSettings {
        val file = File(files, OPTION_FILE)
        var name = DEFAULT_OPTION
        if (file.isFile) {
            val chosen = file.readText().trim()
            if (ModelSettings.option(chosen).isSuccess) {
                name = chosen
            } else {
                Log.w(TAG, "SETTINGS ignored $OPTION_FILE: not a model option name")
            }
        }
        return ModelSettings(TIMEOUT_MILLIS, ModelSettings.option(name).getOrThrow())
    }
}

/** Installs [DebugModelSettings] as [VerdictModels.settings] when the debug process starts. */
class DebugModelSettingsInstaller : ContentProvider() {
    override fun onCreate(): Boolean {
        val files = context?.filesDir ?: return false
        val settings = DebugModelSettings.read(files)
        VerdictModels.settings = settings
        Log.i(DebugModelSettings.TAG, "SETTINGS option=${settings.optionName} timeout_ms=${settings.timeoutMillis}")
        return true
    }

    override fun query(uri: Uri, projection: Array<out String>?, selection: String?, selectionArgs: Array<out String>?, sortOrder: String?): Cursor? = null

    override fun getType(uri: Uri): String? = null

    override fun insert(uri: Uri, values: ContentValues?): Uri? = null

    override fun delete(uri: Uri, selection: String?, selectionArgs: Array<out String>?): Int = 0

    override fun update(uri: Uri, values: ContentValues?, selection: String?, selectionArgs: Array<out String>?): Int = 0
}
