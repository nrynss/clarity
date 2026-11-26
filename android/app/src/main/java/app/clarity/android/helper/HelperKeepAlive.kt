package app.clarity.android.helper

import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import android.util.Log
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.withTimeoutOrNull

/**
 * A short foreground service held only while the helper's model check runs, and stopped as soon
 * as it ends: it shows a silent "Checking a message" notification and does no work of its own.
 * Whether it lets the model run is what T5.7 measured on the Pixel (see the T5.7 notes).
 */
class HelperKeepAliveService : Service() {
    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        try {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
                startForeground(HelperNotifier.WORKING_ID, HelperNotifier.working(this), ServiceInfo.FOREGROUND_SERVICE_TYPE_SHORT_SERVICE)
            } else {
                startForeground(HelperNotifier.WORKING_ID, HelperNotifier.working(this))
            }
            HelperKeepAlive.started?.complete("fgs")
        } catch (e: Exception) {
            HelperKeepAlive.started?.complete("denied:${e.javaClass.simpleName}")
            stopSelf()
        }
        return START_NOT_STICKY
    }

    /** A short service has about three minutes; the model's budget is 90 s, so this is a backstop only. */
    override fun onTimeout(startId: Int, fgsType: Int) {
        Log.w(HelperListener.TAG, "HELPER keep-alive timed out")
        stopSelf()
    }
}

object HelperKeepAlive {
    @Volatile
    internal var started: CompletableDeferred<String>? = null

    /** Starts the service and waits (up to 2 s) until it is in the foreground. Returns how it went, for the log. */
    suspend fun start(context: Context): String {
        val signal = CompletableDeferred<String>()
        started = signal
        return try {
            context.startForegroundService(Intent(context, HelperKeepAliveService::class.java))
            withTimeoutOrNull(START_WAIT_MILLIS) { signal.await() } ?: "no-start"
        } catch (e: IllegalStateException) {
            // ForegroundServiceStartNotAllowedException (Android 12+) is an IllegalStateException.
            "denied:${e.javaClass.simpleName}"
        } catch (e: SecurityException) {
            "denied:${e.javaClass.simpleName}"
        }
    }

    fun stop(context: Context) {
        started = null
        context.stopService(Intent(context, HelperKeepAliveService::class.java))
    }

    private const val START_WAIT_MILLIS = 2_000L
}
