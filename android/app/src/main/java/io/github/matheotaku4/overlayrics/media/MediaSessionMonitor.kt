package io.github.matheotaku4.overlayrics.media

import android.content.ComponentName
import android.content.Context
import android.content.pm.PackageManager
import android.media.MediaMetadata
import android.media.session.MediaController
import android.media.session.MediaSessionManager
import android.media.session.PlaybackState
import android.os.Handler
import android.os.Looper
import android.os.SystemClock

/**
 * Lit les MediaSession actives (Spotify, YouTube Music, lecteurs locaux…).
 *
 * - Choisit la session via [SessionPicker] (lecteur préféré, sinon celle qui
 *   joue, sinon celle déjà suivie, sinon la première avec un titre ou un
 *   artiste).
 * - Émet un état complet à chaque changement de lecture ou de métadonnées, et
 *   `null` quand plus aucune session n'expose de morceau ; expose aussi la
 *   liste des lecteurs actifs pour le choix du lecteur préféré.
 * - Transmet la pochette du lecteur (octets ou URI) pour l'affichage Panneau.
 * - La position est estimée à l'heure d'émission à partir de
 *   `PlaybackState.position`, `playbackSpeed` et `lastPositionUpdateTime`.
 *
 * Sans accès aux notifications, l'enregistrement échoue proprement
 * (`SecurityException`) et l'overlay réessaie toutes les 2 s.
 */
class MediaSessionMonitor(
    context: Context,
    private val preferredPlayer: () -> String = { "" },
    private val onPlayers: (List<PlayerInfo>) -> Unit = {},
    private val onNowPlaying: (NowPlaying?) -> Unit,
) {
    private val handler = Handler(Looper.getMainLooper())
    private val appContext = context.applicationContext
    private val manager = appContext.getSystemService(MediaSessionManager::class.java)
    private val component = ComponentName(appContext, MediaListenerService::class.java)
    private var controllers: List<MediaController> = emptyList()
    private val callbacks = HashMap<MediaController, MediaController.Callback>()
    private var selected: MediaController? = null
    private var started = false
    private var registered = false
    private var lastEmitted: NowPlaying? = null

    private val sessionsListener = MediaSessionManager.OnActiveSessionsChangedListener { list ->
        updateSessions(list ?: emptyList())
    }

    private val sessionCallback = object : MediaController.Callback() {
        override fun onPlaybackStateChanged(state: PlaybackState?) = selectAndEmit()
        override fun onMetadataChanged(metadata: MediaMetadata?) = selectAndEmit()
        override fun onSessionDestroyed() = refreshSessions()
    }

    private val retry = object : Runnable {
        override fun run() {
            if (!started || registered) return
            tryRegister()
            if (!registered) handler.postDelayed(this, RETRY_MS)
        }
    }

    fun start() {
        if (started) return
        started = true
        tryRegister()
        scheduleRetry()
    }

    fun stop() {
        if (!started) return
        started = false
        handler.removeCallbacks(retry)
        unregisterListener()
        registered = false
        lastEmitted = null
    }

    /** Relit la session à suivre (après un changement de lecteur préféré). */
    fun reconsider() {
        if (registered) selectAndEmit()
    }

    private fun scheduleRetry() {
        handler.removeCallbacks(retry)
        if (started && !registered) handler.postDelayed(retry, RETRY_MS)
    }

    private fun tryRegister() {
        try {
            manager.addOnActiveSessionsChangedListener(sessionsListener, component, handler)
            registered = true
        } catch (_: Exception) {
            registered = false
            return
        }
        try {
            updateSessions(manager.getActiveSessions(component))
        } catch (_: Exception) {
            // Accès refusé ou erreur du système : on retire l'écouteur et on réessaiera.
            unregisterListener()
            registered = false
        }
    }

    private fun unregisterListener() {
        if (registered) {
            try {
                manager.removeOnActiveSessionsChangedListener(sessionsListener)
            } catch (_: Exception) {
                // Déjà retiré.
            }
        }
        clearCallbacks()
        controllers = emptyList()
        selected = null
    }

    private fun refreshSessions() {
        if (!registered) return
        try {
            updateSessions(manager.getActiveSessions(component))
        } catch (_: Exception) {
            // Accès retiré pendant le service : on repasse en attente.
            unregisterListener()
            registered = false
            emit()
            scheduleRetry()
        }
    }

    private fun clearCallbacks() {
        for ((controller, callback) in callbacks) {
            try {
                controller.unregisterCallback(callback)
            } catch (_: Exception) {
                // Session déjà détruite.
            }
        }
        callbacks.clear()
    }

    private fun candidateOf(controller: MediaController): SessionCandidate {
        val pkg = controller.packageName.orEmpty()
        val token = controller.sessionToken.toString()
        return SessionCandidate(
            id = if (pkg.isNotEmpty()) pkg else token,
            playing = controller.playbackState?.state == PlaybackState.STATE_PLAYING,
            hasMetadata = hasMetadata(controller),
            packageName = pkg,
        )
    }

    private fun updateSessions(list: List<MediaController>) {
        clearCallbacks()
        controllers = list
        for (controller in list) {
            try {
                controller.registerCallback(sessionCallback, handler)
                callbacks[controller] = sessionCallback
            } catch (_: Exception) {
                // Session disparue entre-temps.
            }
        }
        emitPlayers()
        selectAndEmit()
    }

    private fun emitPlayers() {
        val players = controllers.map { controller ->
            val pkg = controller.packageName.orEmpty()
            val candidate = candidateOf(controller)
            PlayerInfo(
                id = pkg,
                label = appLabel(pkg),
                playing = candidate.playing,
                hasMetadata = candidate.hasMetadata,
            )
        }.distinctBy { it.id }.filter { it.id.isNotEmpty() }
        onPlayers(players)
    }

    private fun appLabel(pkg: String): String {
        if (pkg.isEmpty()) return "Lecteur"
        return try {
            val pm = appContext.packageManager
            val info = pm.getApplicationInfo(pkg, 0)
            pm.getApplicationLabel(info).toString()
        } catch (_: PackageManager.NameNotFoundException) {
            pkg
        } catch (_: Exception) {
            pkg
        }
    }

    private fun selectAndEmit() {
        val candidates = controllers.map { candidateOf(it) }
        val chosenId = SessionPicker.pick(
            candidates,
            selected?.let { if (it.packageName.isNotEmpty()) it.packageName else it.sessionToken.toString() },
            preferredPlayer(),
        )?.id
        selected = if (chosenId == null) {
            null
        } else {
            controllers.firstOrNull {
                val pkg = it.packageName.orEmpty()
                (if (pkg.isNotEmpty()) pkg else it.sessionToken.toString()) == chosenId
            }
        }
        emit()
    }

    private fun emit() {
        val now = selected?.let { buildNowPlaying(it) }
        if (now == null) {
            if (lastEmitted != null) {
                lastEmitted = null
                onNowPlaying(null)
            }
            return
        }
        if (now.sameState(lastEmitted)) return
        lastEmitted = now
        onNowPlaying(now)
    }

    private fun hasMetadata(controller: MediaController): Boolean = metadataOf(controller) != null

    private data class Meta(val title: String, val artist: String, val album: String)

    private fun metadataOf(controller: MediaController): Meta? {
        val metadata = try {
            controller.metadata
        } catch (_: Exception) {
            null
        } ?: return null
        val title = pickString(
            metadata.getString(MediaMetadata.METADATA_KEY_TITLE),
            metadata.getString(MediaMetadata.METADATA_KEY_DISPLAY_TITLE),
        )
        val artist = pickString(
            metadata.getString(MediaMetadata.METADATA_KEY_ARTIST),
            metadata.getString(MediaMetadata.METADATA_KEY_ALBUM_ARTIST),
        )
        if (title.isEmpty() && artist.isEmpty()) return null
        return Meta(title, artist, metadata.getString(MediaMetadata.METADATA_KEY_ALBUM).orEmpty().trim())
    }

    private fun buildNowPlaying(controller: MediaController): NowPlaying? {
        val metadata = try {
            controller.metadata
        } catch (_: Exception) {
            null
        }
        val title = pickString(
            metadata?.getString(MediaMetadata.METADATA_KEY_TITLE),
            metadata?.getString(MediaMetadata.METADATA_KEY_DISPLAY_TITLE),
        )
        val artist = pickString(
            metadata?.getString(MediaMetadata.METADATA_KEY_ARTIST),
            metadata?.getString(MediaMetadata.METADATA_KEY_ALBUM_ARTIST),
        )
        if (title.isEmpty() && artist.isEmpty()) return null
        val album = metadata?.getString(MediaMetadata.METADATA_KEY_ALBUM).orEmpty().trim()
        val durationMs = metadata?.getLong(MediaMetadata.METADATA_KEY_DURATION)?.takeIf { it > 0L }
        val artUri = pickString(
            metadata?.getString(MediaMetadata.METADATA_KEY_ALBUM_ART_URI),
            metadata?.getString(MediaMetadata.METADATA_KEY_ART_URI),
            metadata?.getString(MediaMetadata.METADATA_KEY_DISPLAY_ICON_URI),
        ).takeIf { it.isNotEmpty() }
        val artBitmap = metadata?.getBitmap(MediaMetadata.METADATA_KEY_ALBUM_ART)
            ?: metadata?.getBitmap(MediaMetadata.METADATA_KEY_ART)
            ?: metadata?.getBitmap(MediaMetadata.METADATA_KEY_DISPLAY_ICON)
        val artBytes = artBitmap?.let { bmp ->
            try {
                java.io.ByteArrayOutputStream().use { out ->
                    bmp.compress(android.graphics.Bitmap.CompressFormat.JPEG, 92, out)
                    out.toByteArray()
                }
            } catch (_: Exception) {
                null
            }
        }
        val state = try {
            controller.playbackState
        } catch (_: Exception) {
            null
        }
        val playing = state?.state == PlaybackState.STATE_PLAYING
        val speed = state?.playbackSpeed?.takeIf { it.isFinite() && it > 0.05f && it <= 4f } ?: 1f
        val now = SystemClock.elapsedRealtime()
        val rawPosition = when {
            state == null -> 0L
            playing && state.lastPositionUpdateTime > 0L -> {
                val elapsed = (now - state.lastPositionUpdateTime).coerceAtLeast(0L)
                state.position + (elapsed * speed).toLong()
            }
            else -> state.position
        }
        val position = rawPosition.coerceAtLeast(0L)
            .let { if (durationMs != null) it.coerceAtMost(durationMs) else it }
        return NowPlaying(
            title = title,
            artist = artist,
            album = album,
            durationMs = durationMs,
            positionMs = position,
            playing = playing,
            speed = speed,
            playerPackage = controller.packageName.orEmpty(),
            artUri = artUri,
            artBytes = artBytes,
        )
    }

    private fun pickString(vararg values: String?): String =
        values.firstOrNull { !it.isNullOrBlank() }?.trim().orEmpty()

    companion object {
        private const val RETRY_MS = 2_000L
    }
}
