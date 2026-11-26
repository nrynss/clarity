package app.clarity.android

import android.content.Intent
import android.os.Bundle
import android.view.View
import android.widget.ImageView
import android.widget.ScrollView
import android.widget.TextView
import androidx.activity.ComponentActivity
import androidx.lifecycle.lifecycleScope
import app.clarity.android.allowlist.AllowlistActivity
import app.clarity.android.allowlist.PersonalAllowlist
import app.clarity.android.helper.HelperSection
import app.clarity.android.intake.IntakeActivity
import app.clarity.android.reminder.ModelStatus
import app.clarity.android.reminder.ReminderHome
import app.clarity.android.report.Reports
import app.clarity.android.verdict.Ui
import com.google.firebase.FirebaseApp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/**
 * The home screen (T5.4): what Clarity does, the way in (check a message, or share one from
 * another app), the trusted senders and contacts (T5.5's entry, carried forward), who an ASK
 * SOMEONE goes to, and how many reports wait on the phone. The app's only launcher entry.
 *
 * The start-up checks ([BootChecks]) still run on every start and are logged; debug builds
 * also list them at the bottom. The AI Logic probe is not a start-up check: it runs only when
 * the launch intent carries the `ai_probe` extra, and only in debuggable builds.
 */
class MainActivity : ComponentActivity() {
    private lateinit var trusted: TextView
    private lateinit var reports: TextView
    private lateinit var helper: HelperSection
    private var checks: TextView? = null
    private lateinit var modelStatus: ModelStatus.Line

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContentView(buildScreen())
        val app = FirebaseApp.getApps(this).firstOrNull()
        val probeAi = intent.getBooleanExtra("ai_probe", false) && BuildConfig.DEBUG
        // T5.5's on-device proof (AllowlistActivity is not exported): same pattern as the
        // AI Logic probe, debug builds only.
        if (intent.getBooleanExtra("allowlist_proof", false) && BuildConfig.DEBUG) {
            startActivity(Intent(this, AllowlistActivity::class.java).putExtra("proof", true))
        }

        lifecycleScope.launch {
            show(BootChecks.bridge())
            show(BootChecks.firebaseStatus(app))
            if (app != null) {
                show(BootChecks.appCheck(app))
                show(BootChecks.remoteConfig(app))
                if (probeAi) show(BootChecks.aiLogic(app))
            }
            show("done")
        }
    }

    override fun onResume() {
        super.onResume()
        modelStatus.start()
        helper.refresh()
        val contact = PersonalAllowlist.repositoryOrNull()?.trusted()
        trusted.text =
            if (contact == null) getString(R.string.home_trusted_none) else getString(R.string.home_trusted, contact.name.ifBlank { contact.number })
        lifecycleScope.launch {
            val count = withContext(Dispatchers.IO) { Reports.repository(applicationContext).count() }
            reports.text = getString(R.string.home_reports, count)
            reports.visibility = if (count > 0) View.VISIBLE else View.GONE
        }
    }

    override fun onPause() {
        modelStatus.stop()
        super.onPause()
    }

    private fun show(line: String) {
        checks?.append(line + "\n")
    }

    private fun buildScreen(): View {
        val ctx = this
        val column = Ui.column(ctx, padH = 24, padV = 32)
        column.addView(
            Ui.text(ctx, 44f, R.color.clarity_brand, bold = true).apply {
                setText(R.string.home_title)
                typeface = android.graphics.Typeface.create("sans-serif-black", android.graphics.Typeface.NORMAL)
            },
        )
        column.addView(
            Ui.text(ctx, 19f, R.color.clarity_ink).apply {
                setText(R.string.home_tagline)
                layoutParams = Ui.matchWidth(Ui.dp(ctx, 12))
            },
        )
        // T8.10: share a message, get a verdict. Decorative: the tagline above says the same.
        column.addView(
            ImageView(ctx).apply {
                setImageResource(R.drawable.home_illustration)
                adjustViewBounds = true
                scaleType = ImageView.ScaleType.FIT_CENTER
                importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
                layoutParams = Ui.matchWidth(Ui.dp(ctx, 24))
            },
        )
        column.addView(
            Ui.primary(ctx, Ui.color(ctx, R.color.clarity_brand), getString(R.string.home_check)) {
                startActivity(Intent(ctx, IntakeActivity::class.java).putExtra(IntakeActivity.EXTRA_CLEAR, true))
            }.apply {
                id = R.id.home_check
                layoutParams = Ui.matchWidth(Ui.dp(ctx, 24))
            },
        )
        column.addView(
            Ui.text(ctx, 15f, R.color.clarity_ink_soft).apply {
                setText(R.string.home_share_hint)
                layoutParams = Ui.matchWidth(Ui.dp(ctx, 12))
            },
        )
        column.addView(
            Ui.secondary(ctx, Ui.color(ctx, R.color.clarity_brand), getString(R.string.allowlist_title)) {
                startActivity(Intent(ctx, AllowlistActivity::class.java))
            }.apply {
                id = R.id.home_allowlist
                layoutParams = Ui.matchWidth(Ui.dp(ctx, 32))
            },
        )
        trusted =
            Ui.text(ctx, 15f, R.color.clarity_ink_soft).apply {
                id = R.id.home_trusted
                layoutParams = Ui.matchWidth(Ui.dp(ctx, 10))
            }
        column.addView(trusted)
        reports =
            Ui.text(ctx, 15f, R.color.clarity_ink_soft).apply {
                id = R.id.home_reports
                visibility = View.GONE
                layoutParams = Ui.matchWidth(Ui.dp(ctx, 6))
            }
        column.addView(reports)
        // T5.9: the on-device model's state, and the daily reminder's switch.
        modelStatus = ModelStatus.Line(this, lifecycleScope)
        column.addView(modelStatus.view.apply { layoutParams = Ui.matchWidth(Ui.dp(ctx, 6)) })
        column.addView(ReminderHome.view(this))
        // T5.7: the helper section (notification warnings).
        helper = HelperSection(this)
        column.addView(helper.view.apply { id = R.id.helper_section; layoutParams = Ui.matchWidth(Ui.dp(ctx, 32)) })
        if (BuildConfig.DEBUG) {
            column.addView(
                Ui.text(ctx, 12f, R.color.clarity_ink_soft, bold = true).apply {
                    setText(R.string.home_checks_label)
                    isAllCaps = true
                    layoutParams = Ui.matchWidth(Ui.dp(ctx, 40))
                },
            )
            checks =
                Ui.text(ctx, 12f, R.color.clarity_ink_soft).apply {
                    id = R.id.home_checks
                    typeface = android.graphics.Typeface.MONOSPACE
                    layoutParams = Ui.matchWidth(Ui.dp(ctx, 4))
                }
            column.addView(checks)
        }
        return ScrollView(ctx).apply {
            fitsSystemWindows = true
            setBackgroundColor(Ui.color(ctx, R.color.clarity_background))
            addView(column)
        }
    }
}
