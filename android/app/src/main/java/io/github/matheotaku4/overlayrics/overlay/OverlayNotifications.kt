package io.github.matheotaku4.overlayrics.overlay

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import androidx.core.app.NotificationCompat
import io.github.matheotaku4.overlayrics.MainActivity
import io.github.matheotaku4.overlayrics.R

/** Canal, construction et mise à jour de la notification du service au premier plan. */
class OverlayNotifications(private val context: Context) {
    private val manager = context.getSystemService(NotificationManager::class.java)

    fun ensureChannel() {
        if (manager.getNotificationChannel(CHANNEL_ID) != null) return
        val channel = NotificationChannel(
            CHANNEL_ID,
            context.getString(R.string.notification_channel_name),
            NotificationManager.IMPORTANCE_LOW,
        ).apply {
            description = context.getString(R.string.notification_channel_description)
            setShowBadge(false)
        }
        manager.createNotificationChannel(channel)
    }

    fun build(track: TrackUi?, editMode: Boolean = false): Notification {
        val openIntent = PendingIntent.getActivity(
            context,
            0,
            Intent(context, MainActivity::class.java)
                .addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        val stopIntent = PendingIntent.getService(
            context,
            1,
            Intent(context, OverlayService::class.java).setAction(OverlayService.ACTION_STOP),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        val editIntent = PendingIntent.getService(
            context,
            2,
            Intent(context, OverlayService::class.java).setAction(OverlayService.ACTION_TOGGLE_EDIT),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        val text = if (track != null && track.title.isNotBlank()) {
            listOf(track.title, track.artist).filter { it.isNotBlank() }.joinToString(" — ")
        } else {
            context.getString(R.string.notification_text)
        }
        val builder = NotificationCompat.Builder(context, CHANNEL_ID)
            .setSmallIcon(R.drawable.ic_stat_note)
            .setContentTitle(context.getString(R.string.notification_title))
            .setContentText(text)
            .setStyle(NotificationCompat.BigTextStyle().bigText(text))
            .setContentIntent(openIntent)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .setCategory(NotificationCompat.CATEGORY_SERVICE)
            .setForegroundServiceBehavior(NotificationCompat.FOREGROUND_SERVICE_IMMEDIATE)
            .addAction(0, if (editMode) "Terminer l'édition" else "Édition", editIntent)
            .addAction(0, "Paroles", openIntent)
            .addAction(0, context.getString(R.string.notification_stop), stopIntent)
        return builder.build()
    }

    /** Met à jour la notification ; sans autorisation de notification, reste silencieux. */
    fun update(track: TrackUi?, editMode: Boolean = false) {
        try {
            manager.notify(NOTIFICATION_ID, build(track, editMode))
        } catch (_: SecurityException) {
            // Notifications refusées : le service au premier plan reste actif.
        }
    }

    companion object {
        const val NOTIFICATION_ID = 1
        private const val CHANNEL_ID = "overlay"
    }
}
