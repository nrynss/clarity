package app.clarity.android.helper

import android.Manifest
import android.content.ActivityNotFoundException
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import android.provider.Settings
import android.service.notification.NotificationListenerService
import android.util.Log
import android.view.View
import android.widget.LinearLayout
import android.widget.Switch
import android.widget.TextView
import androidx.activity.ComponentActivity
import androidx.activity.result.contract.ActivityResultContracts
import androidx.core.app.NotificationManagerCompat
import app.clarity.android.R
import app.clarity.android.verdict.Ui

/**
 * The home screen's helper section (T5.7): what the helper does, in plain words; one switch to
 * turn it on or off; the system's notification access, with a link to its setting; and the
 * messaging apps it reads, each with its own switch. Turning it on asks for permission to post
 * notifications (Android 13+) right then, in context. Built by [app.clarity.android.MainActivity]
 * in `onCreate`, refreshed in `onResume`.
 */
class HelperSection(private val activity: ComponentActivity) {
    private val settings = HelperSettings.of(activity)
    private val askPost =
        activity.registerForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
            Log.i(HelperListener.TAG, "HELPER post-notifications granted=$granted")
            refresh()
        }

    /** Set when turning the helper on sent the user to the access setting: on return, ask to post warnings. */
    private var askPostOnReturn = false

    private lateinit var toggle: Switch
    private lateinit var status: TextView
    private lateinit var access: View
    private lateinit var allowPost: View
    private lateinit var bubblesNote: TextView
    private lateinit var allowBubbles: View
    private lateinit var appsLabel: TextView
    private lateinit var apps: LinearLayout

    val view: View = build()

    private fun build(): View {
        val ctx = activity
        val column = LinearLayout(ctx).apply { orientation = LinearLayout.VERTICAL }
        column.addView(
            Ui.text(ctx, 20f, R.color.clarity_ink, bold = true).apply { setText(R.string.helper_title) },
        )
        column.addView(
            Ui.text(ctx, 15f, R.color.clarity_ink_soft).apply {
                setText(R.string.helper_explain)
                layoutParams = Ui.matchWidth(Ui.dp(ctx, 8))
            },
        )
        toggle =
            Switch(ctx).apply {
                id = R.id.helper_switch
                setText(R.string.helper_switch)
                textSize = 17f
                setTextColor(Ui.color(ctx, R.color.clarity_ink))
                layoutParams = Ui.matchWidth(Ui.dp(ctx, 12))
                setOnCheckedChangeListener { _, on -> if (on != settings.enabled) turn(on) }
            }
        column.addView(toggle)
        status =
            Ui.text(ctx, 15f, R.color.clarity_ink_soft).apply {
                id = R.id.helper_status
                layoutParams = Ui.matchWidth(Ui.dp(ctx, 8))
            }
        column.addView(status)
        access =
            Ui.secondary(ctx, Ui.color(ctx, R.color.clarity_brand), ctx.getString(R.string.helper_open_access)) { openAccessSetting() }.apply {
                id = R.id.helper_access
                layoutParams = Ui.matchWidth(Ui.dp(ctx, 10))
            }
        column.addView(access)
        allowPost =
            Ui.secondary(ctx, Ui.color(ctx, R.color.clarity_brand), ctx.getString(R.string.helper_allow_post)) { askToPost() }.apply {
                id = R.id.helper_allow_post
                layoutParams = Ui.matchWidth(Ui.dp(ctx, 10))
            }
        column.addView(allowPost)
        bubblesNote =
            Ui.text(ctx, 15f, R.color.clarity_ink_soft).apply {
                setText(R.string.helper_bubbles_off)
                layoutParams = Ui.matchWidth(Ui.dp(ctx, 10))
            }
        column.addView(bubblesNote)
        allowBubbles =
            Ui.secondary(ctx, Ui.color(ctx, R.color.clarity_brand), ctx.getString(R.string.helper_allow_bubbles)) { openBubbleSetting() }.apply {
                id = R.id.helper_allow_bubbles
                layoutParams = Ui.matchWidth(Ui.dp(ctx, 10))
            }
        column.addView(allowBubbles)
        appsLabel =
            Ui.text(ctx, 15f, R.color.clarity_ink, bold = true).apply {
                setText(R.string.helper_apps)
                layoutParams = Ui.matchWidth(Ui.dp(ctx, 16))
            }
        column.addView(appsLabel)
        apps = LinearLayout(ctx).apply { orientation = LinearLayout.VERTICAL }
        column.addView(apps)
        refresh()
        return column
    }

    fun refresh() {
        val ctx = activity
        val on = settings.enabled
        val granted = hasAccess()
        val canPost = HelperNotifier.canPost(ctx)
        toggle.isChecked = on
        if (on && granted && !canPost && askPostOnReturn) {
            askPostOnReturn = false
            askToPost()
        }
        status.setText(
            when {
                !on -> R.string.helper_status_off
                !granted -> R.string.helper_status_no_access
                !canPost -> R.string.helper_status_no_post
                else -> R.string.helper_status_on
            },
        )
        access.visibility = if (on && !granted) View.VISIBLE else View.GONE
        allowPost.visibility = if (on && granted && !canPost) View.VISIBLE else View.GONE
        // Bubbles need Android 11+; where Clarity's are off, say so and link to the setting.
        val noBubbles = on && granted && canPost && Build.VERSION.SDK_INT >= Build.VERSION_CODES.R && !HelperNotifier.bubblesOn(ctx)
        bubblesNote.visibility = if (noBubbles) View.VISIBLE else View.GONE
        allowBubbles.visibility = bubblesNote.visibility
        apps.removeAllViews()
        val listed = if (on) (HelperSettings.smsApps(ctx) + settings.seenApps()).filter { it != ctx.packageName } else emptyList()
        appsLabel.visibility = if (listed.isEmpty()) View.GONE else View.VISIBLE
        listed
            .map { it to (HelperNotifier.appLabel(ctx, it) ?: it) }
            .sortedBy { it.second.lowercase() }
            .forEach { (pkg, label) ->
                apps.addView(
                    Switch(ctx).apply {
                        text = label
                        textSize = 15f
                        setTextColor(Ui.color(ctx, R.color.clarity_ink))
                        isChecked = settings.appOn(pkg)
                        layoutParams = Ui.matchWidth(Ui.dp(ctx, 6))
                        setOnCheckedChangeListener { _, appOn -> settings.setAppOn(pkg, appOn) }
                    },
                )
            }
    }

    private fun turn(on: Boolean) {
        settings.enabled = on
        Log.i(HelperListener.TAG, "HELPER switched ${if (on) "on" else "off"}")
        if (on) {
            NotificationListenerService.requestRebind(HelperListener.component(activity))
            if (!hasAccess()) {
                askPostOnReturn = true
                openAccessSetting()
            } else {
                askToPost()
            }
        } else {
            // Off: the listener reads nothing from now on and asks to be unbound; warnings already
            // in memory are dropped.
            HelperListener.stopAll()
            HelperInbox.clear()
            HelperNotifier.removeAllShortcuts(activity)
        }
        refresh()
    }

    private fun askToPost() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
            activity.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
        ) {
            askPost.launch(Manifest.permission.POST_NOTIFICATIONS)
        } else if (!HelperNotifier.canPost(activity)) {
            open(Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS).putExtra(Settings.EXTRA_APP_PACKAGE, activity.packageName))
        }
    }

    /** Clarity's bubble setting (Android 11+), where the user chooses "All conversations can bubble". */
    private fun openBubbleSetting() {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R) return
        Log.i(HelperListener.TAG, "HELPER bubbles setting opened preference=${HelperNotifier.bubblePreferenceName(activity)}")
        val bubbles = Intent(Settings.ACTION_APP_NOTIFICATION_BUBBLE_SETTINGS).putExtra(Settings.EXTRA_APP_PACKAGE, activity.packageName)
        if (!open(bubbles)) open(Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS).putExtra(Settings.EXTRA_APP_PACKAGE, activity.packageName))
    }

    private fun hasAccess(): Boolean = activity.packageName in NotificationManagerCompat.getEnabledListenerPackages(activity)

    /** The system's notification access setting, at Clarity's own entry where the phone has one (Android 11+). */
    private fun openAccessSetting() {
        val detail =
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                Intent(Settings.ACTION_NOTIFICATION_LISTENER_DETAIL_SETTINGS)
                    .putExtra(Settings.EXTRA_NOTIFICATION_LISTENER_COMPONENT_NAME, HelperListener.component(activity).flattenToString())
            } else {
                null
            }
        if (detail == null || !open(detail)) open(Intent(Settings.ACTION_NOTIFICATION_LISTENER_SETTINGS))
    }

    private fun open(intent: Intent): Boolean =
        try {
            activity.startActivity(intent)
            true
        } catch (e: ActivityNotFoundException) {
            false
        }
}
