package app.clarity.android.helper

import android.content.Intent
import android.os.Bundle
import android.util.Log
import android.view.View
import android.widget.LinearLayout
import android.widget.ProgressBar
import android.widget.ScrollView
import androidx.activity.ComponentActivity
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.lifecycleScope
import androidx.lifecycle.repeatOnLifecycle
import app.clarity.android.MainActivity
import app.clarity.android.R
import app.clarity.android.allowlist.PersonalAllowlist
import app.clarity.android.intake.IntakeSource
import app.clarity.android.model.VerdictModels
import app.clarity.android.verdict.Arg
import app.clarity.android.verdict.Families
import app.clarity.android.verdict.FamilyCatalog
import app.clarity.android.verdict.Line
import app.clarity.android.verdict.Lookups
import app.clarity.android.verdict.Tone
import app.clarity.android.verdict.Ui
import app.clarity.android.verdict.VerdictActivity
import app.clarity.android.verdict.VerdictPresentation
import app.clarity.android.verdict.VerdictSession
import app.clarity.android.verdict.VerdictState
import kotlinx.coroutines.launch

/**
 * The small check inside the helper's bubble (T5.7, "A bubble to ask"). Created only when the
 * user expands the bubble, so a dismissed bubble checks nothing and spends nothing. It runs the
 * same check as a shared message through the app's `VerdictSession`, here in a foreground
 * activity where the on-device model and the network are allowed, and shows the verdict in place
 * ([VerdictPresentation] decides what it says, as on the verdict screen), with "Open in Clarity"
 * for the full screen. Past the daily [CloudCap] it waits for "Check anyway" before checking.
 */
class HelperBubbleActivity : ComponentActivity() {
    private var entry: HelperInbox.Entry? = null
    private var loggedRun = 0L

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val e = HelperInbox.peek(intent.getIntExtra(HelperOpenActivity.EXTRA_ENTRY, -1))
        entry = e
        if (e == null) {
            Log.i(HelperListener.TAG, "HELPER bubble: message no longer in memory")
            setContentView(page { body -> body.addView(say(getString(R.string.helper_gone))) })
            return
        }
        if (e.run == 0L) {
            if (HelperSettings.of(this).cap().allowed()) start(e) else Log.i(HelperListener.TAG, "HELPER bubble: daily cap reached, waiting for a tap")
        }
        lifecycleScope.launch {
            repeatOnLifecycle(Lifecycle.State.STARTED) {
                VerdictSession.runner.state.collect { render(e, it) }
            }
        }
    }

    // T5.10: a collapsed bubble stops the check's model call; expanding it again runs the check again.
    override fun onStart() {
        super.onStart()
        // The bubble is a foreground entry point: a process that started in the background
        // may still owe the on-device preparation (issue #51).
        VerdictModels.prepareInBackground()
        VerdictSession.runner.shown()
    }

    override fun onStop() {
        VerdictSession.runner.hidden(changing = isChangingConfigurations)
        super.onStop()
    }

    private fun start(e: HelperInbox.Entry) {
        e.run = VerdictSession.runner.start(IntakeSource.SHARED_TEXT, HelperCheck.work(this, e.message))
        Log.i(HelperListener.TAG, "HELPER bubble check started importance=${HelperListener.importance()}")
    }

    private fun render(e: HelperInbox.Entry, state: VerdictState) {
        val run = runOf(state)
        val view =
            when {
                e.run == 0L -> page { body -> limit(body, e) }
                run != e.run -> page { body -> replaced(body, e) }
                else -> verdict(state)
            }
        if (state is VerdictState.Done && run == e.run && loggedRun != run) {
            loggedRun = run
            Log.i(HelperListener.TAG, "HELPER bubble verdict=${state.result.verdict} path=${state.result.model.path} outcome=${state.result.model.outcome}")
        }
        setContentView(view)
    }

    private fun verdict(state: VerdictState): View {
        val repo = PersonalAllowlist.repositoryOrNull()
        val look =
            Lookups(
                family = { id -> Families.current(this).lookup(id, FamilyCatalog.ENGLISH) },
                contacts = repo?.contacts().orEmpty(),
                trusted = repo?.trusted(),
                onDevice = VerdictModels.onDevice,
            )
        val screen = VerdictPresentation.screen(state, look)
        val ctx = this
        val column = LinearLayout(ctx).apply { orientation = LinearLayout.VERTICAL }
        val hero = Ui.column(ctx, padH = 20, padV = 18).apply { setBackgroundColor(Ui.color(ctx, toneColor(screen.tone))) }
        hero.addView(
            Ui.text(ctx, 12f, R.color.clarity_on_tone_soft, bold = true).apply {
                setText(if (screen.final) R.string.verdict_eyebrow else R.string.verdict_eyebrow_pending)
                isAllCaps = true
                letterSpacing = 0.12f
            },
        )
        hero.addView(
            Ui.text(ctx, 30f, R.color.clarity_on_tone, bold = true).apply {
                id = R.id.helper_bubble_headline
                setText(screen.headline)
                layoutParams = Ui.matchWidth(Ui.dp(ctx, 6))
            },
        )
        screen.family?.let { name ->
            hero.addView(Ui.text(ctx, 17f, R.color.clarity_on_tone, bold = true).apply { text = name })
        }
        column.addView(hero)
        val body = Ui.column(ctx, padH = 20, padV = 16)
        if (!screen.final) {
            body.addView(ProgressBar(ctx).apply { isIndeterminate = true; layoutParams = Ui.matchWidth() })
        }
        for (line in screen.lines) body.addView(say(text(line)))
        screen.source?.let { body.addView(Ui.text(ctx, 14f, R.color.clarity_ink_soft).apply { text = text(it); layoutParams = Ui.matchWidth(Ui.dp(ctx, 10)) }) }
        body.addView(
            Ui.primary(ctx, Ui.color(ctx, R.color.clarity_brand), getString(R.string.helper_bubble_open)) {
                startActivity(Intent(ctx, VerdictActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
            }.apply {
                id = R.id.helper_bubble_open
                layoutParams = Ui.matchWidth(Ui.dp(ctx, 16))
            },
        )
        column.addView(body)
        return ScrollView(ctx).apply {
            setBackgroundColor(Ui.color(ctx, R.color.clarity_background))
            addView(column)
        }
    }

    private fun limit(body: LinearLayout, e: HelperInbox.Entry) {
        body.addView(say(getString(R.string.helper_bubble_limit, CloudCap.MAX_BUBBLE_CLOUD_CHECKS_PER_DAY)))
        body.addView(
            Ui.primary(this, Ui.color(this, R.color.clarity_brand), getString(R.string.helper_bubble_check_anyway)) { start(e) }.apply {
                id = R.id.helper_bubble_check
                layoutParams = Ui.matchWidth(Ui.dp(this@HelperBubbleActivity, 16))
            },
        )
    }

    /** Another check (a share, a paste, another bubble) took the app's one check over. */
    private fun replaced(body: LinearLayout, e: HelperInbox.Entry) {
        body.addView(say(getString(R.string.helper_bubble_replaced)))
        body.addView(
            Ui.primary(this, Ui.color(this, R.color.clarity_brand), getString(R.string.helper_bubble_check_again)) { start(e) }.apply {
                id = R.id.helper_bubble_check
                layoutParams = Ui.matchWidth(Ui.dp(this@HelperBubbleActivity, 16))
            },
        )
    }

    private fun page(fill: (LinearLayout) -> Unit): View {
        val ctx = this
        val body = Ui.column(ctx, padH = 20, padV = 20)
        body.addView(Ui.text(ctx, 20f, R.color.clarity_ink, bold = true).apply { setText(R.string.helper_bubble_ask) })
        entry?.message?.let { m -> HelperNotifier.whereFrom(ctx, m) }?.let { body.addView(say(it)) }
        fill(body)
        if (entry == null) {
            body.addView(
                Ui.secondary(ctx, Ui.color(ctx, R.color.clarity_brand), getString(R.string.helper_bubble_open)) {
                    startActivity(Intent(ctx, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
                }.apply { layoutParams = Ui.matchWidth(Ui.dp(ctx, 16)) },
            )
        }
        return ScrollView(ctx).apply {
            setBackgroundColor(Ui.color(ctx, R.color.clarity_background))
            addView(body)
        }
    }

    private fun say(text: String) =
        Ui.text(this, 16f, R.color.clarity_ink).apply {
            this.text = text
            layoutParams = Ui.matchWidth(Ui.dp(this@HelperBubbleActivity, 10))
        }

    private fun text(line: Line): String =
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

    private fun toneColor(tone: Tone): Int =
        when (tone) {
            Tone.REAL -> R.color.clarity_real
            Tone.ASK -> R.color.clarity_ask
            Tone.FAKE -> R.color.clarity_fake
            Tone.PENDING -> R.color.clarity_pending
            Tone.PROBLEM -> R.color.clarity_problem
        }

    private fun runOf(state: VerdictState): Long =
        when (state) {
            VerdictState.Idle -> 0
            is VerdictState.Reading -> state.run
            is VerdictState.Checking -> state.run
            is VerdictState.Done -> state.run
            is VerdictState.Problem -> state.run
        }
}
