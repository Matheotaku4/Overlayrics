package io.github.matheotaku4.overlayrics.ui

import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.provider.Settings
import androidx.core.app.NotificationManagerCompat

/** Vrai si Overlayrics figure dans la liste des services d'écoute des notifications. */
fun hasNotificationAccess(context: Context): Boolean {
    val flat = Settings.Secure.getString(
        context.contentResolver,
        "enabled_notification_listeners",
    ) ?: return false
    val expected = ComponentName(context.packageName, "io.github.matheotaku4.overlayrics.media.MediaListenerService")
        .flattenToString()
    val expectedShort = ComponentName(context.packageName, "io.github.matheotaku4.overlayrics.media.MediaListenerService")
        .flattenToShortString()
    return flat.split(':').any { entry ->
        entry == expected || entry == expectedShort ||
            ComponentName.unflattenFromString(entry)?.let { it.packageName == context.packageName } == true
    }
}

/** Ouvre l'écran système « Accès aux notifications ». */
fun openNotificationAccessSettings(context: Context) {
    val intent = Intent(Settings.ACTION_NOTIFICATION_LISTENER_SETTINGS)
        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
    try {
        context.startActivity(intent)
    } catch (_: Exception) {
        try {
            context.startActivity(Intent(Settings.ACTION_SETTINGS).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
        } catch (_: Exception) {
            // Aucun écran de réglages disponible.
        }
    }
}

/** Ouvre l'écran système « Affichage par-dessus les autres applications » pour Overlayrics. */
fun openOverlaySettings(context: Context) {
    val specific = Intent(
        Settings.ACTION_MANAGE_OVERLAY_PERMISSION,
        Uri.parse("package:${context.packageName}"),
    ).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
    try {
        context.startActivity(specific)
    } catch (_: Exception) {
        try {
            context.startActivity(
                Intent(Settings.ACTION_MANAGE_OVERLAY_PERMISSION).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
            )
        } catch (_: Exception) {
            // Aucun écran de réglages disponible.
        }
    }
}

/** Les notifications du service au premier plan sont-elles autorisées ? */
fun hasNotificationPermission(context: Context): Boolean =
    NotificationManagerCompat.from(context).areNotificationsEnabled()
