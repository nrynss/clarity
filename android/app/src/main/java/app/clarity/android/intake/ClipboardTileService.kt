package app.clarity.android.intake

import android.app.PendingIntent
import android.content.Intent
import android.os.Build
import android.service.quicksettings.Tile
import android.service.quicksettings.TileService

/**
 * The "Check clipboard" Quick Settings tile (T5.8). A tile cannot read the clipboard itself:
 * Android 10+ lets only the foreground app do that. So a tap opens Clarity's check screen,
 * collapsing the shade, and the screen reads the clipboard once it has focus. It reads nothing,
 * stores nothing and holds no permission.
 */
class ClipboardTileService : TileService() {
    override fun onStartListening() {
        super.onStartListening()
        qsTile?.apply {
            state = Tile.STATE_INACTIVE
            updateTile()
        }
    }

    override fun onClick() {
        super.onClick()
        val open =
            Intent(this, IntakeActivity::class.java)
                .setAction(IntakeParser.ACTION_CHECK_CLIPBOARD)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        if (Build.VERSION.SDK_INT >= 34) {
            val pending = PendingIntent.getActivity(this, 0, open, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
            startActivityAndCollapse(pending)
        } else {
            @Suppress("DEPRECATION")
            startActivityAndCollapse(open)
        }
    }
}
