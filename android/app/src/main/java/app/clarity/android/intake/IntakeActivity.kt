package app.clarity.android.intake

import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Bundle
import android.util.Log
import android.view.Gravity
import android.view.View
import android.widget.Button
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import androidx.activity.ComponentActivity
import androidx.core.content.IntentCompat
import androidx.lifecycle.lifecycleScope
import app.clarity.android.R
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/**
 * The four ways a message gets in, on one plain screen: a text or image share (the manifest
 * makes this the share target), paste, and the post-call debrief. Every path ends in
 * [IntakePipeline] and then [IntakeSeam]. The message text is never logged, only its
 * source, length and the verdict.
 */
class IntakeActivity : ComponentActivity() {
    private lateinit var reader: MlKitTextReader
    private lateinit var pipeline: IntakePipeline
    private lateinit var messageField: EditText
    private lateinit var debriefField: EditText
    private lateinit var status: TextView

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        reader = MlKitTextReader(this)
        pipeline = IntakePipeline(reader, CoreTextEngine)
        setContentView(buildScreen())
        if (savedInstanceState == null) handle(intent)
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        handle(intent)
    }

    override fun onDestroy() {
        reader.close()
        super.onDestroy()
    }

    private fun handle(incoming: Intent) {
        val action = incoming.action
        if (action != IntakeParser.ACTION_SEND && action != IntakeParser.ACTION_SEND_MULTIPLE) return
        val input = IntakeParser.parse(toRequest(incoming))
        setStatus(getString(R.string.intake_working))
        lifecycleScope.launch {
            val outcome = withContext(Dispatchers.Default) { pipeline.run(input) }
            finish(outcome, if (input is IntakeInput.Images) IntakeSource.SHARED_IMAGE else IntakeSource.SHARED_TEXT)
        }
    }

    private fun toRequest(incoming: Intent): IntakeRequest {
        val streams = mutableListOf<String>()
        if (incoming.action == IntakeParser.ACTION_SEND_MULTIPLE) {
            IntentCompat.getParcelableArrayListExtra(incoming, Intent.EXTRA_STREAM, Uri::class.java)
                ?.forEach { streams += it.toString() }
        } else {
            IntentCompat.getParcelableExtra(incoming, Intent.EXTRA_STREAM, Uri::class.java)
                ?.let { streams += it.toString() }
        }
        // Senders also list the stream in the intent's ClipData, which is what carries the grant.
        if (streams.isEmpty()) {
            incoming.clipData?.let { clip ->
                for (i in 0 until clip.itemCount) clip.getItemAt(i).uri?.let { streams += it.toString() }
            }
        }
        return IntakeRequest(incoming.action, incoming.type, incoming.getCharSequenceExtra(Intent.EXTRA_TEXT), streams)
    }

    private fun typed(source: IntakeSource, raw: String) {
        setStatus(getString(R.string.intake_working))
        lifecycleScope.launch {
            val outcome = withContext(Dispatchers.Default) { pipeline.typed(source, raw) }
            finish(outcome, source)
        }
    }

    private fun finish(outcome: IntakeOutcome, source: IntakeSource) {
        when (outcome) {
            is IntakeOutcome.Judged -> {
                val r = outcome.result
                Log.i(
                    TAG,
                    "INTAKE source=${r.source.label} len=${r.text.length} stage=${r.stage} " +
                        "floor=${r.floor} final=${r.verdict} reason=${r.reason} families=${r.families.size}",
                )
                setStatus("")
                IntakeSeam.presenter.present(this, r)
            }
            IntakeOutcome.NoText -> note(source, "no-text", R.string.intake_no_text)
            IntakeOutcome.Unsupported -> note(source, "unsupported", R.string.intake_unsupported)
            is IntakeOutcome.Unreadable -> note(source, "unreadable cause=${outcome.cause}", R.string.intake_unreadable)
        }
    }

    private fun note(source: IntakeSource, what: String, message: Int) {
        Log.i(TAG, "INTAKE source=${source.label} outcome=$what")
        findViewById<TextView>(R.id.intake_result)?.text = ""
        setStatus(getString(message))
    }

    private fun setStatus(text: String) {
        status.text = text
    }

    private fun pasteFromClipboard() {
        val clip = (getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager).primaryClip
        val text = clip?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.coerceToText(this)?.toString().orEmpty()
        messageField.setText(text)
        setStatus(if (text.isEmpty()) getString(R.string.intake_clipboard_empty) else "")
    }

    private fun buildScreen(): View {
        val pad = (16 * resources.displayMetrics.density).toInt()
        val column = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL; setPadding(pad, pad, pad, pad) }

        fun label(res: Int) = TextView(this).apply { setText(res); textSize = 16f; setPadding(0, pad, 0, 0) }

        fun button(res: Int, buttonId: Int, onClick: () -> Unit) =
            Button(this).apply { setText(res); id = buttonId; setOnClickListener { onClick() } }

        messageField =
            EditText(this).apply {
                id = R.id.intake_message
                setHint(R.string.intake_message_hint)
                minLines = 4
                gravity = Gravity.TOP
            }
        debriefField =
            EditText(this).apply {
                id = R.id.intake_debrief
                setHint(R.string.intake_debrief_hint)
                minLines = 3
                gravity = Gravity.TOP
            }
        status = TextView(this).apply { id = R.id.intake_status; setPadding(0, pad, 0, 0) }

        column.addView(label(R.string.intake_message_label))
        column.addView(messageField)
        column.addView(button(R.string.intake_paste, R.id.intake_paste_button) { pasteFromClipboard() })
        column.addView(
            button(R.string.intake_check, R.id.intake_check_button) {
                typed(IntakeSource.PASTE, messageField.text.toString())
            },
        )
        column.addView(label(R.string.intake_debrief_label))
        column.addView(debriefField)
        column.addView(
            button(R.string.intake_debrief_button_label, R.id.intake_debrief_button) {
                typed(IntakeSource.DEBRIEF, debriefField.text.toString())
            },
        )
        column.addView(status)
        column.addView(TextView(this).apply { id = R.id.intake_result; textSize = 20f; setPadding(0, pad, 0, 0) })
        return ScrollView(this).apply { fitsSystemWindows = true; addView(column) }
    }

    private companion object {
        const val TAG = "ClarityIntake"
    }
}
