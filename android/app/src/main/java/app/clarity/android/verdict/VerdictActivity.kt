package app.clarity.android.verdict

import android.app.AlertDialog
import android.content.ActivityNotFoundException
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.graphics.drawable.Animatable
import android.net.Uri
import android.os.Bundle
import android.os.SystemClock
import android.text.TextUtils
import android.util.Log
import android.util.TypedValue
import android.view.Gravity
import android.view.View
import android.widget.Button
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.ProgressBar
import android.widget.RadioButton
import android.widget.RadioGroup
import android.widget.ScrollView
import android.widget.TextView
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.core.view.ViewCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.lifecycleScope
import androidx.lifecycle.repeatOnLifecycle
import app.clarity.android.R
import app.clarity.android.allowlist.AllowlistActivity
import app.clarity.android.allowlist.PersonalAllowlist
import app.clarity.android.intake.IntakeActivity
import app.clarity.android.intake.IntakeResult
import app.clarity.android.intake.IntakeSource
import app.clarity.android.model.VerdictModels
import app.clarity.android.report.ReportChannel
import app.clarity.android.report.ReportRecord
import app.clarity.android.report.Reports
import app.clarity.android.report.SubmissionTextProblem
import app.clarity.android.submit.Consent
import app.clarity.android.submit.ConsentContent
import app.clarity.android.submit.FirestoreSubmission
import app.clarity.android.submit.Submission
import app.clarity.android.submit.SubmissionResult
import app.clarity.android.submit.SubmissionResultSink
import app.clarity.android.submit.sendResult
import app.clarity.ffi.redact
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** The visible result of a consented write; a timeout is still queued, not a failed send. */
internal fun submissionFeedback(result: SubmissionResult): Int =
    when (result) {
        SubmissionResult.SENT -> R.string.submit_done
        SubmissionResult.ALREADY_SENT -> R.string.submit_already_sent
        SubmissionResult.QUEUED -> R.string.submit_queued
        SubmissionResult.FAILED -> R.string.submit_failed
    }

/** Performs at most one write per run; repeated SENT/QUEUED results never reach the sink again. */
internal suspend fun submitOnceForRun(
    runner: VerdictRunner,
    run: Long,
    content: ConsentContent,
    sink: SubmissionResultSink,
): SubmissionResult? {
    if (!runner.tryBeginSubmission(run)) return runner.rememberedSubmissionResult(run)
    var recorded = false
    return try {
        withContext(NonCancellable + Dispatchers.IO) {
            // Record inside the non-cancellable block: cancellation can discard withContext's
            // return value, but it cannot undo a completed sink result already remembered.
            val result = Submission.sendResult(content, Consent.Accepted, sink)
            runner.finishSubmission(run, result)
            recorded = true
            result
        }
    } finally {
        if (!recorded) runner.finishSubmission(run, null)
    }
}

/** Visible feedback instead of a silent return when redaction leaves nothing sendable. */
internal fun submissionTextFeedback(problem: SubmissionTextProblem): Int =
    when (problem) {
        SubmissionTextProblem.BLANK -> R.string.submit_blank
        SubmissionTextProblem.TOO_LONG -> R.string.submit_too_long
    }

/**
 * The verdict screen: one giant word (REAL, FAKE, ASK SOMEONE), why in one line, where the
 * verdict came from, and the verdict's one action. While the model is still checking, the
 * screen is the neutral "checking" state with the engine's floor shown as "so far", never as a
 * verdict ([VerdictPresentation] decides that, and its tests pin it). It follows
 * [VerdictSession]'s state, so it survives rotation and coming back from another screen.
 */
class VerdictActivity : ComponentActivity() {
    private val runner = VerdictSession.runner
    private var channel: ReportChannel? = null
    private var shownRun = -1L
    private var ticker: Job? = null

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        channel = ReportChannel.fromCode(savedInstanceState?.getString(STATE_CHANNEL))
        shownRun = savedInstanceState?.getLong(STATE_RUN, -1L) ?: -1L
        lifecycleScope.launch {
            repeatOnLifecycle(Lifecycle.State.STARTED) {
                runner.state.collect { render(it) }
            }
        }
    }

    // T5.10: a check whose screen leaves the foreground stops its model call and runs again here.
    override fun onStart() {
        super.onStart()
        runner.shown()
    }

    override fun onStop() {
        runner.hidden(changing = isChangingConfigurations)
        super.onStop()
    }

    override fun onSaveInstanceState(outState: Bundle) {
        super.onSaveInstanceState(outState)
        channel?.let { outState.putString(STATE_CHANNEL, it.code) }
        outState.putLong(STATE_RUN, shownRun)
    }

    private fun render(state: VerdictState) {
        val run = runOf(state)
        if (run != shownRun) {
            // A new check: forget the last one's channel choice.
            if (shownRun != -1L) channel = null
            shownRun = run
        }
        val repo = PersonalAllowlist.repositoryOrNull()
        val look =
            Lookups(
                family = { id -> Families.current(this).lookup(id, FamilyCatalog.ENGLISH) },
                contacts = repo?.contacts().orEmpty(),
                trusted = repo?.trusted(),
                onDevice = VerdictModels.onDevice,
            )
        val screen = VerdictPresentation.screen(state, look)
        Log.i(TAG, "VERDICT run=$run state=${state.javaClass.simpleName} tone=${screen.tone} final=${screen.final} action=${screen.action}")
        setContentView(build(state, screen))
    }

    private fun runOf(state: VerdictState): Long =
        when (state) {
            VerdictState.Idle -> 0
            is VerdictState.Reading -> state.run
            is VerdictState.Checking -> state.run
            is VerdictState.Done -> state.run
            is VerdictState.Problem -> state.run
        }

    private fun toneColor(tone: Tone): Int =
        Ui.color(
            this,
            when (tone) {
                Tone.REAL -> R.color.clarity_real
                Tone.ASK -> R.color.clarity_ask
                Tone.FAKE -> R.color.clarity_fake
                Tone.PENDING -> R.color.clarity_pending
                Tone.PROBLEM -> R.color.clarity_problem
            },
        )

    /** A line's text: its resource with every argument resolved. */
    private fun say(line: Line): String =
        getString(
            line.res,
            *line.args.map { arg ->
                when (arg) {
                    is Arg.Plain -> arg.text
                    is Arg.Res -> getString(arg.id)
                    is Arg.Joined -> arg.ids.joinToString(getString(R.string.verdict_list_separator)) { getString(it) }
                }
            }.toTypedArray(),
        )

    private fun build(state: VerdictState, screen: Screen): View {
        ticker?.cancel()
        val ctx = this
        val tone = toneColor(screen.tone)
        val page = LinearLayout(ctx).apply { orientation = LinearLayout.VERTICAL }

        // --- the hero: the verdict, as large as the screen allows -----------------------------
        val hero = Ui.column(ctx, padH = 24, padV = 28).apply { setBackgroundColor(tone) }
        hero.addView(
            Ui.text(ctx, 13f, R.color.clarity_on_tone_soft, bold = true).apply {
                setText(if (screen.final) R.string.verdict_eyebrow else R.string.verdict_eyebrow_pending)
                letterSpacing = 0.12f
                isAllCaps = true
            },
        )
        // T8.10: the verdict's mark on a white disc, or, while the model is still checking, the
        // calm checking visual: nothing provisional wears a verdict's mark (Marks.verdict). Both
        // are decorative; the headline says the same in words.
        val mark = Marks.verdict(screen.tone)
        if (mark != null) {
            hero.addView(
                ImageView(ctx).apply {
                    setImageResource(mark)
                    importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
                    background = Ui.rounded(Ui.color(ctx, R.color.clarity_on_tone), Ui.dp(ctx, 36).toFloat())
                    val pad = Ui.dp(ctx, 14)
                    setPadding(pad, pad, pad, pad)
                    layoutParams = LinearLayout.LayoutParams(Ui.dp(ctx, 72), Ui.dp(ctx, 72)).apply { topMargin = Ui.dp(ctx, 20) }
                },
            )
        } else {
            hero.addView(
                ImageView(ctx).apply {
                    setImageResource(R.drawable.checking_animated)
                    importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
                    layoutParams = LinearLayout.LayoutParams(Ui.dp(ctx, 160), Ui.dp(ctx, 88)).apply { topMargin = Ui.dp(ctx, 20) }
                    (drawable as? Animatable)?.start()
                },
            )
        }
        hero.addView(
            TextView(ctx).apply {
                id = R.id.verdict_headline
                setText(screen.headline)
                setTextColor(Ui.color(ctx, R.color.clarity_on_tone))
                typeface = android.graphics.Typeface.create("sans-serif-black", android.graphics.Typeface.NORMAL)
                maxLines = 1
                letterSpacing = -0.01f
                setAutoSizeTextTypeUniformWithConfiguration(28, 72, 2, TypedValue.COMPLEX_UNIT_SP)
                layoutParams = LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, Ui.dp(ctx, 88)).apply { topMargin = Ui.dp(ctx, 8) }
                gravity = Gravity.CENTER_VERTICAL or Gravity.START
            },
        )
        screen.family?.let { name ->
            hero.addView(
                Ui.text(ctx, 22f, R.color.clarity_on_tone, bold = true).apply {
                    id = R.id.verdict_family
                    text = name
                },
            )
        }
        if (screen.waiting) {
            hero.addView(
                ProgressBar(ctx, null, android.R.attr.progressBarStyleHorizontal).apply {
                    isIndeterminate = true
                    indeterminateTintList = android.content.res.ColorStateList.valueOf(Ui.color(ctx, R.color.clarity_on_tone))
                    layoutParams = Ui.matchWidth(Ui.dp(ctx, 16))
                },
            )
            if (state is VerdictState.Checking) {
                val elapsed =
                    Ui.text(ctx, 15f, R.color.clarity_on_tone_soft).apply {
                        id = R.id.verdict_elapsed
                        layoutParams = Ui.matchWidth(Ui.dp(ctx, 4))
                    }
                hero.addView(elapsed)
                val started = SystemClock.elapsedRealtime() - (System.currentTimeMillis() - state.sinceMillis).coerceAtLeast(0)
                ticker =
                    lifecycleScope.launch {
                        while (true) {
                            elapsed.text = getString(R.string.verdict_elapsed, ((SystemClock.elapsedRealtime() - started) / 1000).toInt())
                            delay(1000)
                        }
                    }
            }
        }
        page.addView(hero)

        // --- why, and where it came from -----------------------------------------------------
        val body = Ui.column(ctx, padH = 24, padV = 20)
        val lines = Ui.column(ctx, padH = 0).apply { id = R.id.verdict_lines }
        screen.lines.forEachIndexed { i, line ->
            lines.addView(
                Ui.text(ctx, if (i == 0) 20f else 17f, if (i == 0) R.color.clarity_ink else R.color.clarity_ink_soft, bold = i == 0).apply {
                    text = say(line)
                    layoutParams = Ui.matchWidth(if (i == 0) 0 else Ui.dp(ctx, 10))
                },
            )
        }
        body.addView(lines)

        // T5.3f: a final floor that was kept because the check could not finish says so plainly.
        // VerdictPresentation sets this only on a finished check with no usable model answer, so
        // it can never appear while the screen is still checking or before the model's chance.
        screen.incompleteNote?.let { note ->
            body.addView(
                Ui.text(ctx, 15f, R.color.clarity_ink_soft).apply {
                    text = say(note)
                    setPadding(Ui.dp(ctx, 14), Ui.dp(ctx, 12), Ui.dp(ctx, 14), Ui.dp(ctx, 12))
                    background = Ui.rounded(Ui.color(ctx, R.color.clarity_surface), Ui.dp(ctx, 12).toFloat(), Ui.dp(ctx, 1), Ui.color(ctx, R.color.clarity_line))
                    layoutParams = Ui.matchWidth(Ui.dp(ctx, 12))
                },
            )
        }

        if (screen.chip != null || screen.source != null) {
            body.addView(
                Ui.text(ctx, 12f, R.color.clarity_ink_soft, bold = true).apply {
                    setText(if (screen.final) R.string.verdict_source_label else R.string.verdict_source_label_pending)
                    isAllCaps = true
                    letterSpacing = 0.1f
                    layoutParams = Ui.matchWidth(Ui.dp(ctx, 24))
                },
            )
            screen.chip?.let { chip ->
                body.addView(
                    Ui.text(ctx, 15f, R.color.clarity_ink, bold = true).apply {
                        id = R.id.verdict_chip
                        text = say(chip)
                        // T8.10: where the verdict came from, as a mark beside the words (decorative).
                        Marks.source(chip)?.let { setCompoundDrawablesRelativeWithIntrinsicBounds(it, 0, 0, 0) }
                        compoundDrawablePadding = Ui.dp(ctx, 8)
                        gravity = Gravity.CENTER_VERTICAL
                        background = Ui.rounded(Ui.color(ctx, R.color.clarity_chip), Ui.dp(ctx, 20).toFloat())
                        setPadding(Ui.dp(ctx, 14), Ui.dp(ctx, 6), Ui.dp(ctx, 14), Ui.dp(ctx, 6))
                        layoutParams =
                            LinearLayout.LayoutParams(LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT).apply {
                                topMargin = Ui.dp(ctx, 8)
                            }
                    },
                )
            }
            screen.source?.let { source ->
                body.addView(
                    Ui.text(ctx, 15f, R.color.clarity_ink_soft).apply {
                        id = R.id.verdict_source
                        text = say(source)
                        layoutParams = Ui.matchWidth(Ui.dp(ctx, 8))
                    },
                )
            }
        }

        // --- the action -------------------------------------------------------------------------
        val done = state as? VerdictState.Done
        when (screen.action) {
            Action.FORWARD -> if (done != null) body.addView(forwardButton(done.result, screen, tone))
            Action.BLOCK_AND_REPORT -> if (done != null) addBlockAndReport(body, done, tone)
            Action.BACK -> body.addView(Ui.primary(ctx, tone, getString(R.string.verdict_back)) { finish() }.apply { layoutParams = Ui.matchWidth(Ui.dp(ctx, 24)) })
            Action.NONE -> Unit
        }

        // T6.1: the consented submission sits alongside forward / block-and-report. It stays
        // dormant until the person opens the consent screen and explicitly accepts.
        if (screen.submitWithConsent && done != null) {
            body.addView(
                Ui.secondary(ctx, tone, getString(R.string.submit_button)) { showConsent(done) }.apply {
                    layoutParams = Ui.matchWidth(Ui.dp(ctx, 12))
                },
            )
        }

        // --- the message, and the ways on ----------------------------------------------------
        val result = done?.result
        val message = result?.text ?: (state as? VerdictState.Checking)?.provisional?.text
        if (message != null) {
            body.addView(
                Ui.text(ctx, 12f, R.color.clarity_ink_soft, bold = true).apply {
                    setText(R.string.verdict_message_label)
                    isAllCaps = true
                    letterSpacing = 0.1f
                    layoutParams = Ui.matchWidth(Ui.dp(ctx, 28))
                },
            )
            val sender = result?.sender ?: (state as? VerdictState.Checking)?.provisional?.sender
            sender?.let {
                body.addView(Ui.text(ctx, 15f, R.color.clarity_ink, bold = true).apply { text = getString(R.string.verdict_from, it); layoutParams = Ui.matchWidth(Ui.dp(ctx, 8)) })
            }
            body.addView(quote(message))
        }
        if (result != null && result.sender == null && result.source != IntakeSource.SHARED_IMAGE) {
            body.addView(
                Ui.link(ctx, Ui.color(ctx, R.color.clarity_brand), getString(R.string.verdict_add_sender)) {
                    startActivity(
                        Intent(ctx, IntakeActivity::class.java)
                            .putExtra(IntakeActivity.EXTRA_PREFILL, result.text)
                            .addFlags(Intent.FLAG_ACTIVITY_CLEAR_TOP or Intent.FLAG_ACTIVITY_SINGLE_TOP),
                    )
                    finish()
                }.apply {
                    id = R.id.verdict_add_sender
                    layoutParams = Ui.matchWidth(Ui.dp(ctx, 16))
                },
            )
        }
        if (screen.final || state is VerdictState.Problem) {
            body.addView(
                Ui.link(ctx, Ui.color(ctx, R.color.clarity_brand), getString(R.string.verdict_check_another)) {
                    startActivity(
                        Intent(ctx, IntakeActivity::class.java)
                            .putExtra(IntakeActivity.EXTRA_CLEAR, true)
                            .addFlags(Intent.FLAG_ACTIVITY_CLEAR_TOP or Intent.FLAG_ACTIVITY_SINGLE_TOP),
                    )
                    finish()
                }.apply {
                    id = R.id.verdict_check_another
                    layoutParams = Ui.matchWidth(Ui.dp(ctx, 4))
                },
            )
        }
        body.setBackgroundColor(Ui.color(ctx, R.color.clarity_background))
        body.layoutParams = LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, 0, 1f)
        page.addView(body)
        // The hero's colour runs under the status bar; the body fills the rest of the screen.
        WindowCompat.getInsetsController(window, window.decorView).isAppearanceLightStatusBars = false
        // Edge to edge: the hero runs under the status bar, the body's background under the
        // navigation bar, each padded by its inset.
        val heroTop = hero.paddingTop
        val bodyBottom = body.paddingBottom
        ViewCompat.setOnApplyWindowInsetsListener(page) { _, insets ->
            val bars = insets.getInsets(WindowInsetsCompat.Type.systemBars())
            hero.setPadding(hero.paddingLeft, heroTop + bars.top, hero.paddingRight, hero.paddingBottom)
            body.setPadding(body.paddingLeft, body.paddingTop, body.paddingRight, bodyBottom + bars.bottom)
            insets
        }
        return ScrollView(ctx).apply {
            isFillViewport = true
            setBackgroundColor(Ui.color(ctx, R.color.clarity_background))
            addView(page, FrameLayout.LayoutParams(FrameLayout.LayoutParams.MATCH_PARENT, FrameLayout.LayoutParams.MATCH_PARENT))
        }
    }

    private fun quote(message: String): View {
        val ctx = this
        val text =
            Ui.text(ctx, 16f, R.color.clarity_ink).apply {
                id = R.id.verdict_message
                this.text = message
                maxLines = 6
                ellipsize = TextUtils.TruncateAt.END
                setPadding(Ui.dp(ctx, 16), Ui.dp(ctx, 12), Ui.dp(ctx, 16), Ui.dp(ctx, 12))
                background = Ui.rounded(Ui.color(ctx, R.color.clarity_surface), Ui.dp(ctx, 12).toFloat(), Ui.dp(ctx, 1), Ui.color(ctx, R.color.clarity_line))
                setOnClickListener { maxLines = if (maxLines == 6) Int.MAX_VALUE else 6 }
            }
        return FrameLayout(ctx).apply {
            layoutParams = Ui.matchWidth(Ui.dp(ctx, 8))
            addView(text)
        }
    }

    // --- ASK SOMEONE: forward to the trusted contact -------------------------------------------

    private fun forwardButton(result: IntakeResult, screen: Screen, tone: Int): Button =
        Ui.primary(this, tone, screen.forward?.let(::say).orEmpty()) { forward(result) }.apply {
            id = R.id.verdict_forward
            layoutParams = Ui.matchWidth(Ui.dp(this@VerdictActivity, 24))
        }

    /**
     * One tap: the message to the trusted contact's number in the SMS app (the name is display
     * only), or, with no trusted contact, the allowlist screen to choose one. When no SMS app
     * takes the intent, the standard share sheet does.
     */
    private fun forward(result: IntakeResult) {
        val trusted = PersonalAllowlist.repositoryOrNull()?.trusted()
        if (trusted == null) {
            Log.i(TAG, "FORWARD no trusted contact; opening the allowlist")
            startActivity(Intent(this, AllowlistActivity::class.java))
            return
        }
        val body = getString(R.string.verdict_forward_body, result.text)
        val number = trusted.number.filter { it.isDigit() || it == '+' }
        val sms = Intent(Intent.ACTION_SENDTO, Uri.parse("smsto:" + Uri.encode(number))).putExtra("sms_body", body)
        try {
            startActivity(sms)
            Log.i(TAG, "FORWARD sms intent to the trusted contact")
        } catch (_: ActivityNotFoundException) {
            val share = Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, body)
            startActivity(Intent.createChooser(share, getString(R.string.verdict_forward_chooser)))
            Log.i(TAG, "FORWARD no sms app; share sheet")
        }
    }

    // --- FAKE: block and report ---------------------------------------------------------------

    private fun addBlockAndReport(body: LinearLayout, done: VerdictState.Done, tone: Int) {
        val ctx = this
        val result = done.result
        val known = ReportChannel.known(result.source)
        if (known == null) {
            body.addView(
                Ui.text(ctx, 15f, R.color.clarity_ink, bold = true).apply {
                    setText(R.string.verdict_channel_question)
                    layoutParams = Ui.matchWidth(Ui.dp(ctx, 24))
                },
            )
            val group =
                RadioGroup(ctx).apply {
                    orientation = RadioGroup.HORIZONTAL
                    layoutParams = Ui.matchWidth(Ui.dp(ctx, 4))
                }
            val choices =
                listOf(
                    Triple(ReportChannel.SMS, R.id.verdict_channel_sms, R.string.verdict_channel_sms),
                    Triple(ReportChannel.CHAT, R.id.verdict_channel_chat, R.string.verdict_channel_chat),
                    Triple(ReportChannel.CALL, R.id.verdict_channel_call, R.string.verdict_channel_call),
                )
            for ((value, viewId, label) in choices) {
                group.addView(
                    RadioButton(ctx).apply {
                        id = viewId
                        setText(label)
                        textSize = 16f
                        setPadding(0, 0, Ui.dp(ctx, 12), 0)
                        setOnClickListener { channel = value }
                    },
                )
            }
            // Defaulting to what the intake knows: nothing, for a share or a paste, so SMS until chosen.
            group.check(choices.first { it.first == (channel ?: ReportChannel.SMS) }.second)
            if (channel == null) channel = ReportChannel.SMS
            body.addView(group)
        }

        val reported = runner.wasReported(done.run)
        val status =
            Ui.text(ctx, 15f, R.color.clarity_ink_soft).apply {
                id = R.id.verdict_report_status
                visibility = if (reported) View.VISIBLE else View.GONE
                setText(R.string.verdict_report_saved_note)
                layoutParams = Ui.matchWidth(Ui.dp(ctx, 8))
            }
        val report =
            Ui.primary(ctx, tone, getString(if (reported) R.string.verdict_report_saved else R.string.verdict_report)) {}.apply {
                id = R.id.verdict_report
                isEnabled = !reported
                alpha = if (reported) 0.6f else 1f
                layoutParams = Ui.matchWidth(Ui.dp(ctx, 16))
            }
        report.setOnClickListener { saveReport(done, known ?: channel ?: ReportChannel.SMS, report, status) }
        body.addView(report)
        body.addView(status)
        body.addView(
            Ui.secondary(ctx, tone, getString(R.string.verdict_block)) { showBlockGuide(result, known ?: channel ?: ReportChannel.SMS) }.apply {
                id = R.id.verdict_block
                layoutParams = Ui.matchWidth(Ui.dp(ctx, 12))
            },
        )
    }

    /** Writes the durable report record on the phone; nothing leaves it (T6.1 submits with consent). */
    private fun saveReport(done: VerdictState.Done, channel: ReportChannel, button: Button, status: TextView) {
        button.isEnabled = false
        lifecycleScope.launch {
            val count =
                withContext(Dispatchers.IO) {
                    val record = ReportRecord.create(done.result, channel, ::redact) ?: return@withContext null
                    val repo = Reports.repository(applicationContext)
                    if (repo.add(record)) repo.count() else null
                }
            if (count == null) {
                button.isEnabled = true
                status.setText(R.string.verdict_report_failed)
                status.visibility = View.VISIBLE
                Log.w(TAG, "REPORT not saved")
                return@launch
            }
            runner.markReported(done.run)
            button.setText(R.string.verdict_report_saved)
            button.alpha = 0.6f
            status.setText(R.string.verdict_report_saved_note)
            status.visibility = View.VISIBLE
            Log.i(
                TAG,
                "REPORT saved verdict=${done.result.verdict} stage=${done.result.stage} channel=${channel.code} " +
                    "sender=${if (done.result.sender == null) "none" else "kept-locally"} reports=$count",
            )
        }
    }

    // --- T6.1: consented submission -------------------------------------------------------------

    /**
     * Shows the consent screen inside this activity. It displays [ConsentContent.displayedText]
     * verbatim — the same string that goes into the document's `text` — and the only route to a
     * write is the accept button. Opening this screen sends nothing.
     */
    private fun showConsent(done: VerdictState.Done) {
        val result = done.result
        val channel = channel ?: ReportChannel.known(result.source) ?: ReportChannel.SMS
        val redactedText = redact(result.text)
        val problem = ReportRecord.submissionTextProblem(redactedText)
        if (problem != null) {
            Toast.makeText(this, submissionTextFeedback(problem), Toast.LENGTH_LONG).show()
            Log.i(TAG, "SUBMIT consent unavailable reason=${problem.name.lowercase()}")
            return
        }
        val documentId = runner.submissionId(done.run) ?: return
        val record = ReportRecord.create(result, channel, { redactedText }, id = documentId) ?: return
        val content = ConsentContent.from(record) ?: return
        val sink = FirestoreSubmission.sinkOrNull()
        if (sink == null) {
            Toast.makeText(this, R.string.submit_unavailable, Toast.LENGTH_LONG).show()
            return
        }

        val details = Ui.column(this, padH = 24, padV = 8).apply {
            addView(
                Ui.text(context, 15f, R.color.clarity_ink).apply {
                    setText(R.string.submit_explanation)
                    layoutParams = Ui.matchWidth(Ui.dp(context, 8))
                },
            )
            addView(
                Ui.text(context, 12f, R.color.clarity_ink_soft, bold = true).apply {
                    setText(R.string.submit_preview_label)
                    isAllCaps = true
                    letterSpacing = 0.1f
                    layoutParams = Ui.matchWidth(Ui.dp(context, 16))
                },
            )
            addView(
                Ui.text(context, 16f, R.color.clarity_ink).apply {
                    // Verbatim: what the person reads is exactly document["text"].
                    text = content.displayedText
                    setPadding(Ui.dp(context, 16), Ui.dp(context, 12), Ui.dp(context, 16), Ui.dp(context, 12))
                    background =
                        Ui.rounded(
                            Ui.color(context, R.color.clarity_surface),
                            Ui.dp(context, 12).toFloat(),
                            Ui.dp(context, 1),
                            Ui.color(context, R.color.clarity_line),
                        )
                    layoutParams = Ui.matchWidth(Ui.dp(context, 4))
                },
            )
        }
        val view =
            ScrollView(this).apply {
                addView(details, FrameLayout.LayoutParams(FrameLayout.LayoutParams.MATCH_PARENT, FrameLayout.LayoutParams.WRAP_CONTENT))
            }
        AlertDialog.Builder(this)
            .setTitle(R.string.submit_consent_title)
            .setView(view)
            .setPositiveButton(R.string.submit_accept) { _, _ -> submit(done, content, sink) }
            .setNegativeButton(R.string.submit_cancel, null)
            .show()
        Log.i(TAG, "SUBMIT consent shown text_len=${content.displayedText.length}")
    }

    /** The only write path, called from the accept button with accepted consent. */
    private fun submit(done: VerdictState.Done, content: ConsentContent, sink: SubmissionResultSink) {
        lifecycleScope.launch {
            val result = submitOnceForRun(runner, done.run, content, sink) ?: return@launch
            Toast.makeText(this@VerdictActivity, submissionFeedback(result), Toast.LENGTH_LONG).show()
            Log.i(TAG, "SUBMIT ${result.name.lowercase()} text_len=${content.displayedText.length}")
        }
    }

    /** The app cannot block a sender in another app: the steps for the channel, and the sender to copy when known. */
    private fun showBlockGuide(result: IntakeResult, channel: ReportChannel) {
        val dialog =
            AlertDialog.Builder(this)
                .setTitle(R.string.verdict_block_title)
                .setMessage(VerdictPresentation.blockSteps(channel))
                .setNegativeButton(R.string.verdict_block_done, null)
        result.sender?.let { sender ->
            dialog.setPositiveButton(getString(R.string.verdict_block_copy, sender)) { _, _ ->
                val clipboard = getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
                clipboard.setPrimaryClip(ClipData.newPlainText(getString(R.string.verdict_copy_label), sender))
                Toast.makeText(this, R.string.verdict_copied, Toast.LENGTH_SHORT).show()
            }
        }
        dialog.show()
        Log.i(TAG, "BLOCK guide shown channel=${channel.code} copy=${result.sender != null}")
    }

    private companion object {
        const val TAG = "ClarityVerdict"
        const val STATE_CHANNEL = "channel"
        const val STATE_RUN = "run"
    }
}
