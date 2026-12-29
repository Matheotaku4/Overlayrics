package io.github.matheotaku4.overlayrics.media

import android.content.ComponentName
import android.service.notification.NotificationListenerService

/**
 * Service d'écoute des notifications, requis par Android pour lire les
 * MediaSession des autres applications (`MediaSessionManager.getActiveSessions`).
 * Il ne lit ni n'archive aucune notification : sa seule présence autorise
 * [MediaSessionMonitor] à interroger les sessions média actives.
 */
class MediaListenerService : NotificationListenerService() {
    override fun onListenerConnected() {
        super.onListenerConnected()
    }

    override fun onListenerDisconnected() {
        super.onListenerDisconnected()
        try {
            requestRebind(ComponentName(this, MediaListenerService::class.java))
        } catch (_: Exception) {
            // Le système reliera le service au prochain cycle si besoin.
        }
    }
}
