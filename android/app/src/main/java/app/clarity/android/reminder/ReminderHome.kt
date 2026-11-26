package app.clarity.android.reminder

import android.Manifest
import android.content.pm.PackageManager
import android.os.Build
import android.view.View
import android.widget.CompoundButton
import android.widget.LinearLayout
import android.widget.Switch
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.result.contract.ActivityResultContracts
import app.clarity.android.R
import app.clarity.android.verdict.Ui
import java.time.ZonedDateTime

/**
 * The home screen's reminder switch. Turning it on asks for the notification permission
 * there and then (Android 13 and up), unless it is already granted, whoever asked first;
 * if the answer is no, the switch goes back off and says why.
 */
object ReminderHome {
    fun view(activity: ComponentActivity): View {
        val controller = Reminders.controller(activity)
        val prefs = ReminderPrefs(activity)
        val box = Ui.column(activity, padH = 0, padV = 0)
        val switch =
            Switch(activity).apply {
                id = R.id.home_reminder_switch
                setText(R.string.reminder_switch)
                textSize = 16f
                setTextColor(Ui.color(activity, R.color.clarity_ink))
                isChecked = prefs.enabled
                // The app's brand colour when on, a quiet grey when off (not the system accent).
                val brand = Ui.color(activity, R.color.clarity_brand)
                val off = Ui.color(activity, R.color.clarity_ink_soft)
                val states = arrayOf(intArrayOf(android.R.attr.state_checked), intArrayOf())
                thumbTintList = android.content.res.ColorStateList(states, intArrayOf(brand, off))
                trackTintList = android.content.res.ColorStateList(states, intArrayOf(brand and 0x00FFFFFF or 0x66000000, off and 0x00FFFFFF or 0x44000000))
            }
        lateinit var listener: CompoundButton.OnCheckedChangeListener
        fun set(on: Boolean) {
            switch.setOnCheckedChangeListener(null)
            switch.isChecked = on
            switch.setOnCheckedChangeListener(listener)
        }
        val ask =
            activity.activityResultRegistry.register("clarity-reminder-permission", ActivityResultContracts.RequestPermission()) { granted ->
                if (granted) {
                    controller.enable(ZonedDateTime.now())
                } else {
                    set(false)
                    Toast.makeText(activity, R.string.reminder_denied, Toast.LENGTH_LONG).show()
                }
            }
        listener =
            CompoundButton.OnCheckedChangeListener { _, on ->
                if (!on) {
                    controller.disable()
                } else if (Build.VERSION.SDK_INT >= 33 &&
                    activity.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
                ) {
                    ask.launch(Manifest.permission.POST_NOTIFICATIONS)
                } else {
                    controller.enable(ZonedDateTime.now())
                }
            }
        switch.setOnCheckedChangeListener(listener)
        box.addView(switch, LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT))
        box.addView(
            Ui.text(activity, 15f, R.color.clarity_ink_soft).apply {
                setText(R.string.reminder_hint)
                layoutParams = Ui.matchWidth(Ui.dp(activity, 4))
            },
        )
        box.layoutParams = Ui.matchWidth(Ui.dp(activity, 24))
        return box
    }
}
