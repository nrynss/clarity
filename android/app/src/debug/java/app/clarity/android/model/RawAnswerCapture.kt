package app.clarity.android.model

import android.content.ContentProvider
import android.content.ContentValues
import android.database.Cursor
import android.net.Uri
import android.util.Log
import java.io.File

/**
 * Debug builds only (T5.3b): writes the next raw model reply to the app's private files, so
 * the reason core rejects an answer can be read off the device. It is armed per message from
 * outside the app, by a test-set id written to `files/capture/arm`
 * (`adb exec-in run-as app.clarity.android`); one reply disarms it, and an unarmed reply is
 * never written. So only the test-set messages the harness shares are captured. The reply
 * goes to `files/capture/<id>.txt` exactly as the SDK returned it, and the path and token
 * counts to `<id>.meta`; nothing from the reply reaches logcat. Read the files with
 * `adb exec-out run-as app.clarity.android cat files/capture/<id>.txt`, and delete the
 * directory afterwards (android/README.md).
 */
class RawAnswerCapture(private val dir: File) : ReplyTap {
    override fun replied(reply: ModelReply) {
        val arm = File(dir, ARM)
        if (!arm.isFile) return
        val id = arm.readText().trim()
        arm.delete()
        if (!ID.matches(id)) {
            Log.w(TAG, "CAPTURE refused: the arm file does not hold a test-set id")
            return
        }
        val text = reply.text
        if (text != null) File(dir, "$id.txt").writeText(text)
        val u = reply.usage
        File(dir, "$id.meta").writeText(
            "path=${reply.path} form=${reply.form} has_text=${text != null} chars=${text?.length ?: 0} " +
                "prompt_tokens=${u?.prompt ?: "-"} output_tokens=${u?.output ?: "-"}\n",
        )
        Log.i(TAG, "CAPTURE wrote $id path=${reply.path}")
    }

    companion object {
        const val TAG = "ClarityCapture"
        const val DIR = "capture"
        const val ARM = "arm"

        /** A test-set id (`testset/messages.jsonl`): language, then a short kebab-case key. */
        val ID = Regex("^(en|hi|ml)-[a-z0-9-]{1,32}$")
    }
}

/** Installs [RawAnswerCapture] as [VerdictModels.tap] when the debug process starts. */
class RawAnswerCaptureInstaller : ContentProvider() {
    override fun onCreate(): Boolean {
        val files = context?.filesDir ?: return false
        val dir = File(files, RawAnswerCapture.DIR).apply { mkdirs() }
        VerdictModels.tap = RawAnswerCapture(dir)
        return true
    }

    override fun query(uri: Uri, projection: Array<out String>?, selection: String?, selectionArgs: Array<out String>?, sortOrder: String?): Cursor? = null

    override fun getType(uri: Uri): String? = null

    override fun insert(uri: Uri, values: ContentValues?): Uri? = null

    override fun delete(uri: Uri, selection: String?, selectionArgs: Array<out String>?): Int = 0

    override fun update(uri: Uri, values: ContentValues?, selection: String?, selectionArgs: Array<out String>?): Int = 0
}
