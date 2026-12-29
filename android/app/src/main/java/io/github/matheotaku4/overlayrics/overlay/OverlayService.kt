package io.github.matheotaku4.overlayrics.overlay

import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.content.res.Configuration
import android.os.Build
import android.os.IBinder
import android.os.SystemClock
import android.provider.Settings
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat
import io.github.matheotaku4.overlayrics.OverlayricsApp
import io.github.matheotaku4.overlayrics.data.OverlaySettings
import io.github.matheotaku4.overlayrics.data.SettingsStore
import io.github.matheotaku4.overlayrics.lyrics.LyricsDoc
import io.github.matheotaku4.overlayrics.lyrics.LyricsRepository
import io.github.matheotaku4.overlayrics.lyrics.LyricsResult
import io.github.matheotaku4.overlayrics.lyrics.TextMatch
import io.github.matheotaku4.overlayrics.media.MediaSessionMonitor
import io.github.matheotaku4.overlayrics.media.NowPlaying
import io.github.matheotaku4.overlayrics.media.PlaybackClock
import io.github.matheotaku4.overlayrics.media.TrackInfo
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/**
 * Service au premier plan qui orchestre l'overlay : il surveille les
 * MediaSession, cherche et met en cache les paroles, tient l'horloge de
 * lecture et met à jour la fenêtre ([OverlayWindow]) et sa notification
 * ([OverlayNotifications]) selon l'état et les réglages.
 *
 * Tout l'état est confiné au fil principal : les callbacks du lecteur, de
 * Choreographer, des réglages et le retour des requêtes réseau y arrivent.
 * Aucun minuteur de rendu : [LyricsView] demande une image par callback
 * `Choreographer` uniquement pendant la lecture ou une transition.
 */
class OverlayService : Service() {
    private lateinit var app: OverlayricsApp
    private lateinit var settingsStore: SettingsStore
    private lateinit var repository: LyricsRepository
    private lateinit var monitor: MediaSessionMonitor
    private lateinit var window: OverlayWindow
    private lateinit var notifications: OverlayNotifications
    private lateinit var view: LyricsView

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private val clock = PlaybackClock { SystemClock.elapsedRealtime() }

    private var running = false
    private var currentTrack: TrackInfo? = null
    private var currentDoc: LyricsDoc? = null
    private var items: List<DisplayItem> = emptyList()
    private var itemsVersion = 0
    private var trackOffsetMs = 0
    private var lastShowInstrumental: Boolean? = null
    private var loadJob: Job? = null

    override fun onCreate() {
        super.onCreate()
        app = application as OverlayricsApp
        settingsStore = app.settings
        repository = app.repository
        notifications = OverlayNotifications(this).apply { ensureChannel() }
        window = OverlayWindow(this)
        view = LyricsView(this).apply { source = { frameSnapshot() } }
        monitor = MediaSessionMonitor(this) { event -> onNowPlaying(event) }
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action == ACTION_STOP) {
            stopSelf()
            return START_NOT_STICKY
        }
        if (!startForegroundSafely()) return START_NOT_STICKY
        ensureRunning()
        if (intent?.action == ACTION_RETRY) retryLyrics()
        return START_STICKY
    }

    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        refreshWindowLayout()
        view.refresh()
    }

    override fun onDestroy() {
        running = false
        loadJob?.cancel()
        scope.cancel()
        monitor.stop()
        window.hide()
        view.release()
        OverlayState.serviceRunning.value = false
        OverlayState.nowPlaying.value = null
        OverlayState.lyrics.value = LyricsUiState.Idle
        super.onDestroy()
    }

    override fun onBind(intent: Intent?): IBinder? = null

    private fun startForegroundSafely(): Boolean {
        val type = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
            ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE
        } else {
            0
        }
        return try {
            ServiceCompat.startForeground(
                this,
                OverlayNotifications.NOTIFICATION_ID,
                notifications.build(OverlayState.nowPlaying.value),
                type,
            )
            true
        } catch (_: Exception) {
            // Autorisation refusée ou service arrêté entre-temps : on s'arrête proprement.
            stopSelf()
            false
        }
    }

    private fun ensureRunning() {
        if (running) return
        if (!Settings.canDrawOverlays(this) || !window.show(view)) {
            // Autorisation retirée ou fenêtre refusée : on s'arrête proprement.
            stopSelf()
            return
        }
        running = true
        OverlayState.serviceRunning.value = true
        lastShowInstrumental = settingsStore.settings.value.showInstrumental
        monitor.start()
        scope.launch {
            settingsStore.settings.collect { settings -> onSettingsChanged(settings) }
        }
        scope.launch {
            settingsStore.trackOffsetRevision.collect {
                currentTrack?.let { track -> trackOffsetMs = settingsStore.trackOffset(TextMatch.offsetKey(track)) }
                view.refresh()
            }
        }
        updateNotification()
        refreshWindowLayout()
        view.refresh()
    }

    private fun currentCredit(settings: OverlaySettings): String? =
        currentDoc?.creditText(settings.showCredit)

    private fun refreshWindowLayout() {
        if (!window.isAttached) return
        val settings = settingsStore.settings.value
        val heightPx = view.windowHeightPx(settings, settings.style, currentCredit(settings))
        window.update(settings, heightPx)
    }

    private fun frameSnapshot(): LyricsView.Snapshot? {
        val doc = currentDoc ?: return null
        if (items.isEmpty()) return null
        val settings = settingsStore.settings.value
        if (settings.hideOnPause && !clock.isPlaying) return null
        return LyricsView.Snapshot(
            items = items,
            itemsVersion = itemsVersion,
            positionMs = clock.positionMs() + settings.offsetMs + trackOffsetMs,
            playing = clock.isPlaying,
            style = settings.style,
            settings = settings,
            credit = doc.creditText(settings.showCredit),
            sync = doc.sync,
        )
    }

    private fun rebuildItems() {
        val doc = currentDoc
        val settings = settingsStore.settings.value
        items = if (doc == null) {
            emptyList()
        } else {
            DisplayList.build(
                doc = doc,
                showInstrumental = settings.showInstrumental,
                durationMs = doc.durationMs ?: currentTrack?.durationMs,
            )
        }
        itemsVersion++
    }

    private fun onSettingsChanged(settings: OverlaySettings) {
        if (lastShowInstrumental != settings.showInstrumental) {
            lastShowInstrumental = settings.showInstrumental
            rebuildItems()
        }
        refreshWindowLayout()
        view.refresh()
    }

    private fun onNowPlaying(event: NowPlaying?) {
        if (event == null) {
            loadJob?.cancel()
            currentTrack = null
            currentDoc = null
            items = emptyList()
            itemsVersion++
            trackOffsetMs = 0
            clock.reset()
            OverlayState.nowPlaying.value = null
            OverlayState.lyrics.value = LyricsUiState.Idle
            if (running) {
                updateNotification()
                refreshWindowLayout()
                view.refresh()
            }
            return
        }
        val track = TrackInfo(
            title = event.title,
            artist = event.artist,
            album = event.album,
            durationMs = event.durationMs,
        )
        if (!track.hasMetadata) return
        val previous = currentTrack
        if (previous == null || previous.identity != track.identity) {
            startTrack(track, event)
        } else {
            clock.update(event.playing, event.positionMs, event.speed, event.durationMs)
            if (OverlayState.nowPlaying.value?.playing != event.playing) {
                OverlayState.nowPlaying.value = TrackUi(
                    title = track.title,
                    artist = track.artist,
                    album = track.album,
                    playing = event.playing,
                    durationMs = track.durationMs,
                )
                if (running) updateNotification()
            }
            if (running) view.refresh()
        }
    }

    private fun startTrack(track: TrackInfo, event: NowPlaying) {
        currentTrack = track
        clock.reset()
        clock.update(event.playing, event.positionMs, event.speed, event.durationMs)
        trackOffsetMs = settingsStore.trackOffset(TextMatch.offsetKey(track))
        currentDoc = null
        rebuildItems()
        OverlayState.nowPlaying.value = TrackUi(
            title = track.title,
            artist = track.artist,
            album = track.album,
            playing = event.playing,
            durationMs = track.durationMs,
        )
        OverlayState.lyrics.value = LyricsUiState.Loading
        if (running) {
            updateNotification()
            refreshWindowLayout()
            view.refresh()
        }
        launchLoad(track)
    }

    /** Relance la recherche de paroles pour le morceau courant (bouton « Réessayer »). */
    private fun retryLyrics() {
        val track = currentTrack ?: return
        if (!running) return
        loadJob?.cancel()
        currentDoc = null
        rebuildItems()
        OverlayState.lyrics.value = LyricsUiState.Loading
        refreshWindowLayout()
        view.refresh()
        launchLoad(track)
    }

    private fun launchLoad(track: TrackInfo) {
        loadJob?.cancel()
        loadJob = scope.launch {
            val result = withContext(Dispatchers.IO) { repository.load(track) }
            applyResult(track, result)
        }
    }

    private fun applyResult(track: TrackInfo, result: LyricsResult) {
        if (currentTrack?.identity != track.identity) return
        when (result) {
            is LyricsResult.Found -> {
                currentDoc = result.doc
                rebuildItems()
                OverlayState.lyrics.value = if (result.doc.instrumentalOnly) {
                    LyricsUiState.Instrumental
                } else {
                    LyricsUiState.Ready(result.doc.sourceLabel, result.doc.sync, result.cached)
                }
            }
            LyricsResult.NotFound -> {
                currentDoc = null
                rebuildItems()
                OverlayState.lyrics.value = LyricsUiState.NotFound
            }
            is LyricsResult.Failed -> {
                currentDoc = null
                rebuildItems()
                OverlayState.lyrics.value = LyricsUiState.Error(result.message)
            }
        }
        if (running) {
            refreshWindowLayout()
            view.refresh()
        }
    }

    private fun updateNotification() {
        if (running) notifications.update(OverlayState.nowPlaying.value)
    }

    companion object {
        const val ACTION_START = "io.github.matheotaku4.overlayrics.action.START"
        const val ACTION_STOP = "io.github.matheotaku4.overlayrics.action.STOP"
        const val ACTION_RETRY = "io.github.matheotaku4.overlayrics.action.RETRY"

        /** Démarre l'overlay (sans effet si les autorisations manquent : le service s'arrête seul). */
        fun start(context: Context) {
            try {
                ContextCompat.startForegroundService(
                    context,
                    Intent(context, OverlayService::class.java).setAction(ACTION_START),
                )
            } catch (_: Exception) {
                // Démarrage refusé par le système (arrière-plan restreint).
            }
        }

        /** Relance la recherche de paroles du morceau courant. */
        fun retry(context: Context) {
            try {
                context.startService(Intent(context, OverlayService::class.java).setAction(ACTION_RETRY))
            } catch (_: Exception) {
                // Service arrêté ou démarrage refusé.
            }
        }

        fun stop(context: Context) {
            try {
                context.stopService(Intent(context, OverlayService::class.java))
            } catch (_: Exception) {
                // Service déjà arrêté.
            }
        }
    }
}
