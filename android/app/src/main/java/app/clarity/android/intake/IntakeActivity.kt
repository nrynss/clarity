package app.clarity.android.intake

import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Bundle
import android.text.InputType
import android.util.Log
import android.view.Gravity
import android.view.View
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import androidx.activity.ComponentActivity
import androidx.core.content.IntentCompat
import app.clarity.android.R
import app.clarity.android.model.VerdictModels
import app.clarity.android.verdict.Ui

/** How text reached the check screen; only a person's own check may reuse the typed From. */
internal enum class SenderEntry { CLIPBOARD, TEXT_SELECTION, CHECK, DEBRIEF }

/** Clipboard and selection entries carry no sender; the Check and debrief buttons use cleaned From. */
internal fun SenderEntry.sender(typedFrom: String?): String? =
    when (this) {
        SenderEntry.CHECK, SenderEntry.DEBRIEF -> cleanSender(typedFrom)
        SenderEntry.CLIPBOARD, SenderEntry.TEXT_SELECTION -> null
    }

/**
 * The check screen: the four ways a message gets in. A text or image share (the manifest makes
 * this the share target) is checked at once, with no sender, since the share sheet carries
 * none. Paste, Check and the post-call debrief use the optional From the user typed (a phone
 * number or an SMS sender header), which the engine reads as a hint. Every path hands its check
 * to [IntakeSeam] (the verdict screen). The message text and the sender are never logged, only
 * the source, the length and the verdict.
 */
class IntakeActivity : ComponentActivity() {
    private lateinit var reader: MlKitTextReader
    private lateinit var pipeline: IntakePipeline
    private lateinit var fromField: EditText
    private lateinit var messageField: EditText
    private lateinit var debriefField: EditText
    private lateinit var status: TextView

    /** Set by the tile: read the clipboard once this screen has focus (T5.8). */
    private var clipboardPending = false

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

    /**
     * A share, a tile check or a reopened check is a foreground entry point: a process whose
     * first use of the engine was a background helper scan may still owe the on-device
     * preparation (issue #51). The latch makes this a no-op once it ran.
     */
    override fun onStart() {
        super.onStart()
        VerdictModels.prepareInBackground()
    }

    /** Android 10+ lets only the focused foreground app read the clipboard, so the tile's check waits for focus. */
    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        if (hasFocus && clipboardPending) {
            clipboardPending = false
            checkClipboard()
        }
    }

    private fun checkClipboard() {
        val text = clipboardText()
        if (TextNormaliser.normalise(text).isEmpty()) {
            setStatus(getString(R.string.intake_clipboard_empty))
            Log.i(TAG, "INTAKE source=${IntakeSource.PASTE.label} outcome=clipboard-empty")
            return
        }
        fromField.setText("")
        messageField.setText(text)
        typed(IntakeSource.PASTE, text, SenderEntry.CLIPBOARD)
    }

    override fun onDestroy() {
        reader.close()
        super.onDestroy()
    }

    private fun handle(incoming: Intent) {
        prefill(incoming)
        val action = incoming.action
        if (IntakeParser.isClipboardCheck(action)) {
            // The tile launched us: wait for focus, then read the clipboard (see onWindowFocusChanged).
            clipboardPending = true
            incoming.action = null
            return
        }
        if (action == IntakeParser.ACTION_PROCESS_TEXT) {
            processText(incoming)
            return
        }
        if (action != IntakeParser.ACTION_SEND && action != IntakeParser.ACTION_SEND_MULTIPLE) return
        val input = IntakeParser.parse(toRequest(incoming))
        // A shared text also lands in the field, so "add the sender and check again" has it.
        if (input is IntakeInput.Text) {
            fromField.setText("")
            messageField.setText(input.text)
        }
        val source = if (input is IntakeInput.Images) IntakeSource.SHARED_IMAGE else IntakeSource.SHARED_TEXT
        setStatus("")
        IntakeSeam.presenter.present(this, source) { onFloor -> logged(source, pipeline.run(input, onFloor)) }
    }

    /**
     * "Check with Clarity" in a text-selection menu. Read-only: the selection is checked like a
     * paste and nothing is ever returned to the app that sent it (no result is set). The check
     * screen then closes, so Back from the verdict goes straight to the app the text came from.
     */
    private fun processText(incoming: Intent) {
        val text = incoming.getCharSequenceExtra(Intent.EXTRA_PROCESS_TEXT)
        val input = IntakeParser.parse(IntakeRequest(incoming.action, incoming.type ?: "text/plain", text, emptyList()))
        incoming.removeExtra(Intent.EXTRA_PROCESS_TEXT)
        if (input !is IntakeInput.Text) {
            setStatus(getString(R.string.intake_no_text))
            Log.i(TAG, "INTAKE source=${IntakeSource.PASTE.label} outcome=no-text")
            return
        }
        fromField.setText("")
        messageField.setText(input.text)
        typed(IntakeSource.PASTE, input.text, SenderEntry.TEXT_SELECTION)
        finish()
    }

    /** The verdict screen's "check again" and "check another" come back here with these extras. */
    private fun prefill(incoming: Intent) {
        if (incoming.getBooleanExtra(EXTRA_CLEAR, false)) {
            messageField.setText("")
            fromField.setText("")
            debriefField.setText("")
            setStatus("")
        }
        incoming.getStringExtra(EXTRA_PREFILL)?.let { text ->
            messageField.setText(text)
            fromField.requestFocus()
            setStatus("")
        }
        incoming.removeExtra(EXTRA_PREFILL)
        incoming.removeExtra(EXTRA_CLEAR)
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

    private fun typed(source: IntakeSource, raw: String, entry: SenderEntry = SenderEntry.CHECK) {
        if (TextNormaliser.normalise(raw).isEmpty()) {
            setStatus(getString(R.string.intake_no_text))
            Log.i(TAG, "INTAKE source=${source.label} outcome=no-text")
            return
        }
        val sender = entry.sender(fromField.text.toString())
        setStatus("")
        IntakeSeam.presenter.present(this, source) { onFloor -> logged(source, pipeline.typed(source, raw, sender, onFloor)) }
    }

    /** One log line per check: the source, length, stage and verdicts; never the text or the sender. */
    private fun logged(source: IntakeSource, outcome: IntakeOutcome): IntakeOutcome {
        when (outcome) {
            is IntakeOutcome.Judged -> {
                val r = outcome.result
                Log.i(
                    TAG,
                    "INTAKE source=${r.source.label} len=${r.text.length} sender=${if (r.sender == null) "none" else "given"} " +
                        "stage=${r.stage} floor=${r.floor} final=${r.verdict} reason=${r.reason} families=${r.families.size} " +
                        "matched=${if (r.matched == null) "no" else "yes"}",
                )
            }
            IntakeOutcome.NoText -> Log.i(TAG, "INTAKE source=${source.label} outcome=no-text")
            IntakeOutcome.Unsupported -> Log.i(TAG, "INTAKE source=${source.label} outcome=unsupported")
            is IntakeOutcome.Unreadable -> Log.i(TAG, "INTAKE source=${source.label} outcome=unreadable cause=${outcome.cause}")
            is IntakeOutcome.Failed -> Log.w(TAG, "INTAKE source=${source.label} outcome=failed cause=${outcome.cause}")
        }
        return outcome
    }

    private fun setStatus(text: String) {
        status.text = text
        status.visibility = if (text.isEmpty()) View.GONE else View.VISIBLE
    }

    private fun clipboardText(): String {
        val clip = (getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager).primaryClip
        return clip?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.coerceToText(this)?.toString().orEmpty()
    }

    private fun pasteFromClipboard() {
        val text = clipboardText()
        messageField.setText(text)
        setStatus(if (text.isEmpty()) getString(R.string.intake_clipboard_empty) else "")
    }

    private fun buildScreen(): View {
        val ctx = this
        val column = Ui.column(ctx, padH = 20, padV = 24)

        fun heading(res: Int) =
            Ui.text(ctx, 20f, R.color.clarity_ink, bold = true).apply {
                setText(res)
                layoutParams = Ui.matchWidth(Ui.dp(ctx, 24))
            }

        fun note(res: Int) = Ui.text(ctx, 14f, R.color.clarity_ink_soft).apply { setText(res) }

        fun field(fieldId: Int, hint: Int, lines: Int) =
            EditText(ctx).apply {
                id = fieldId
                setHint(hint)
                minLines = lines
                gravity = Gravity.TOP or Gravity.START
                textSize = 17f
                background = Ui.rounded(Ui.color(ctx, R.color.clarity_surface), Ui.dp(ctx, 12).toFloat(), Ui.dp(ctx, 1), Ui.color(ctx, R.color.clarity_line))
                val p = Ui.dp(ctx, 14)
                setPadding(p, p, p, p)
                layoutParams = Ui.matchWidth(Ui.dp(ctx, 8))
            }

        column.addView(
            Ui.text(ctx, 28f, R.color.clarity_brand, bold = true).apply { setText(R.string.intake_title) },
        )

        column.addView(heading(R.string.intake_message_label))
        messageField = field(R.id.intake_message, R.string.intake_message_hint, 5)
        column.addView(messageField)
        column.addView(
            Ui.link(ctx, Ui.color(ctx, R.color.clarity_brand), getString(R.string.intake_paste)) { pasteFromClipboard() }.apply {
                id = R.id.intake_paste_button
                layoutParams = LinearLayout.LayoutParams(LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT)
            },
        )

        column.addView(heading(R.string.intake_from_label))
        column.addView(note(R.string.intake_from_explanation))
        fromField =
            field(R.id.intake_from, R.string.intake_from_hint, 1).apply {
                isSingleLine = true
                inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
            }
        column.addView(fromField)

        column.addView(
            Ui.primary(ctx, Ui.color(ctx, R.color.clarity_brand), getString(R.string.intake_check)) {
                typed(IntakeSource.PASTE, messageField.text.toString())
            }.apply {
                id = R.id.intake_check_button
                layoutParams = Ui.matchWidth(Ui.dp(ctx, 20))
            },
        )

        status =
            Ui.text(ctx, 16f, R.color.clarity_fake).apply {
                id = R.id.intake_status
                visibility = View.GONE
                layoutParams = Ui.matchWidth(Ui.dp(ctx, 12))
            }
        column.addView(status)

        column.addView(heading(R.string.intake_debrief_label))
        column.addView(note(R.string.intake_debrief_from_hint))
        debriefField = field(R.id.intake_debrief, R.string.intake_debrief_hint, 3)
        column.addView(debriefField)
        column.addView(
            Ui.secondary(ctx, Ui.color(ctx, R.color.clarity_brand), getString(R.string.intake_debrief_button_label)) {
                typed(IntakeSource.DEBRIEF, debriefField.text.toString(), SenderEntry.DEBRIEF)
            }.apply {
                id = R.id.intake_debrief_button
                layoutParams = Ui.matchWidth(Ui.dp(ctx, 12))
            },
        )
        return ScrollView(ctx).apply {
            fitsSystemWindows = true
            setBackgroundColor(Ui.color(ctx, R.color.clarity_background))
            addView(column)
        }
    }

    companion object {
        private const val TAG = "ClarityIntake"

        /** Text to put in the message field (the verdict screen's "add the sender and check again"). */
        const val EXTRA_PREFILL = "app.clarity.android.intake.PREFILL"

        /** Empty the fields (the verdict screen's "check another message"). */
        const val EXTRA_CLEAR = "app.clarity.android.intake.CLEAR"
    }
}
