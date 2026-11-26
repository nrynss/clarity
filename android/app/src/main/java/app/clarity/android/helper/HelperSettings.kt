package app.clarity.android.helper

import android.content.Context
import android.content.Intent
import android.content.SharedPreferences
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.provider.Telephony
import java.time.LocalDate

/**
 * The helper's settings, on this phone only: whether it is on, which messaging apps the user
 * turned off, which messaging apps it has seen (so the home screen can list them), and the cloud
 * cap's day and count. No message text, sender or verdict is ever written here.
 *
 * Every messaging app is on by default: the phone's SMS apps (the default one and any app that
 * can send an SMS) are listed from the start, and a chat app appears the first time it posts a
 * message notification. The user turns any of them off.
 */
class HelperSettings private constructor(private val prefs: SharedPreferences) : CapStore {
    var enabled: Boolean
        get() = prefs.getBoolean(KEY_ENABLED, false)
        set(value) = prefs.edit().putBoolean(KEY_ENABLED, value).apply()

    fun appOn(pkg: String): Boolean = pkg !in prefs.getStringSet(KEY_OFF, emptySet()).orEmpty()

    fun setAppOn(pkg: String, on: Boolean) {
        val off = prefs.getStringSet(KEY_OFF, emptySet()).orEmpty().toMutableSet()
        if (on) off -= pkg else off += pkg
        prefs.edit().putStringSet(KEY_OFF, off).apply()
    }

    /** Remembers a messaging app the helper has read a notification from, for the home screen's list. */
    fun sawApp(pkg: String) {
        val seen = prefs.getStringSet(KEY_SEEN, emptySet()).orEmpty()
        if (pkg in seen) return
        prefs.edit().putStringSet(KEY_SEEN, seen + pkg).apply()
    }

    fun seenApps(): Set<String> = prefs.getStringSet(KEY_SEEN, emptySet()).orEmpty()

    override fun read(): Pair<String, Int> = (prefs.getString(KEY_CAP_DAY, "") ?: "") to prefs.getInt(KEY_CAP_COUNT, 0)

    override fun write(day: String, count: Int) {
        prefs.edit().putString(KEY_CAP_DAY, day).putInt(KEY_CAP_COUNT, count).apply()
    }

    fun cap(): CloudCap = CloudCap(this, { LocalDate.now().toString() })

    companion object {
        private const val FILE = "clarity_helper"
        private const val KEY_ENABLED = "enabled"
        private const val KEY_OFF = "apps_off"
        private const val KEY_SEEN = "apps_seen"
        private const val KEY_CAP_DAY = "cloud_cap_day"
        private const val KEY_CAP_COUNT = "cloud_cap_count"

        @Volatile
        private var instance: HelperSettings? = null

        fun of(context: Context): HelperSettings =
            instance ?: synchronized(this) {
                instance ?: HelperSettings(context.applicationContext.getSharedPreferences(FILE, Context.MODE_PRIVATE)).also { instance = it }
            }

        /**
         * The phone's SMS apps: the default SMS app and every app that can send an SMS (the
         * manifest's `<queries>` entry makes them visible). Read on demand, never stored.
         */
        fun smsApps(context: Context): Set<String> {
            val pm = context.packageManager
            val found = mutableSetOf<String>()
            Telephony.Sms.getDefaultSmsPackage(context)?.let { found += it }
            val sms = Intent(Intent.ACTION_SENDTO, Uri.parse("smsto:"))
            val resolved =
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                    pm.queryIntentActivities(sms, PackageManager.ResolveInfoFlags.of(0))
                } else {
                    pm.queryIntentActivities(sms, 0)
                }
            resolved.mapNotNullTo(found) { it.activityInfo?.packageName }
            return found
        }
    }
}
