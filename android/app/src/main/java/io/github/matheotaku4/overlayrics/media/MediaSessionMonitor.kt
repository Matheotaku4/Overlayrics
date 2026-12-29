package io.github.matheotaku4.overlayrics.media

import android.content.ComponentName
import android.content.Context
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
 * - Choisit la session via [SessionPicker] (celle qui joue, sinon celle déjà
 *   suivie, sinon la première avec un titre ou un artiste).
 * - Émet un état complet à chaque changement de lecture ou de métadonnées, et
 *   `null` quand plus aucune session n'expose de morceau.
 * - La position est estimée à l'heure d'émission à partir de
 *   `PlaybackState.position`, `playbackSpeed` et `lastPositionUpdateTime`
 *   (même base `elapsedRealtime` que [PlaybackClock]).
 *
 * Sans accès aux notifications, l'enregistrement échoue proprement
 * (`SecurityException`) et l'overlay réessaie toutes les 2 s.
 */
class MediaSessionMonitor(
    context: Context,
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
        selectAndEmit()
    }

    private fun selectAndEmit() {
        val candidates = controllers.map { controller ->
            SessionCandidate(
                id = controller.sessionToken.toString(),
                playing = controller.playbackState?.state == PlaybackState.STATE_PLAYING,
                hasMetadata = hasMetadata(controller),
            )
        }
        val chosenId = SessionPicker.pick(candidates, selected?.sessionToken?.toString())?.id
        selected = if (chosenId == null) {
            null
        } else {
            controllers.firstOrNull { it.sessionToken.toString() == chosenId }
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
        if (now == lastEmitted) return
        lastEmitted = now
        onNowPlaying(now)
    }

    private fun hasMetadata(controller: MediaController): Boolean {
        val metadata = controller.metadata ?: return false
        val title = pickString(
            metadata.getString(MediaMetadata.METADATA_KEY_TITLE),
            metadata.getString(MediaMetadata.METADATA_KEY_DISPLAY_TITLE),
        )
        val artist = pickString(
            metadata.getString(MediaMetadata.METADATA_KEY_ARTIST),
            metadata.getString(MediaMetadata.METADATA_KEY_ALBUM_ARTIST),
        )
        return title.isNotEmpty() || artist.isNotEmpty()
    }

    private fun buildNowPlaying(controller: MediaController): NowPlaying? {
        val metadata = controller.metadata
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
        val state = controller.playbackState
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
        )
    }

    private fun pickString(vararg values: String?): String =
        values.firstOrNull { !it.isNullOrBlank() }?.trim().orEmpty()

    companion object {
        private const val RETRY_MS = 2_000L
    }
}
