package io.github.matheotaku4.overlayrics.overlay

import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.content.res.Configuration
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.net.Uri
import android.os.Build
import android.os.IBinder
import android.os.SystemClock
import android.provider.Settings
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat
import io.github.matheotaku4.overlayrics.OverlayricsApp
import io.github.matheotaku4.overlayrics.data.CoverRepository
import io.github.matheotaku4.overlayrics.data.ManualChoice
import io.github.matheotaku4.overlayrics.data.OverlayPosition
import io.github.matheotaku4.overlayrics.data.OverlaySettings
import io.github.matheotaku4.overlayrics.data.SettingsStore
import io.github.matheotaku4.overlayrics.data.SourceSettings
import io.github.matheotaku4.overlayrics.lyrics.LyricsDoc
import io.github.matheotaku4.overlayrics.lyrics.LyricsRepository
import io.github.matheotaku4.overlayrics.lyrics.LyricsResult
import io.github.matheotaku4.overlayrics.lyrics.TextMatch
import io.github.matheotaku4.overlayrics.media.MediaSessionMonitor
import io.github.matheotaku4.overlayrics.media.NowPlaying
import io.github.matheotaku4.overlayrics.media.PlaybackClock
import io.github.matheotaku4.overlayrics.media.PlayerInfo
import io.github.matheotaku4.overlayrics.media.TrackInfo
import java.io.File
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/**
 * Service au premier plan qui orchestre l'overlay : il surveille les
 * MediaSession, cherche les paroles (cache, choix manuel, cinq sources),
 * charge la pochette, tient l'horloge et l'apprentissage du décalage par
 * lecteur, et met à jour la fenêtre ([OverlayWindow]) et sa notification
 * ([OverlayNotifications]) selon l'état et les réglages.
 */
class OverlayService : Service() {
    private lateinit var app: OverlayricsApp
    private lateinit var settingsStore: SettingsStore
    private lateinit var repository: LyricsRepository
    private lateinit var covers: CoverRepository
    private lateinit var monitor: MediaSessionMonitor
    private lateinit var window: OverlayWindow
    private lateinit var notifications: OverlayNotifications
    private lateinit var view: LyricsView

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private val clock = PlaybackClock { SystemClock.elapsedRealtime() }

    private var running = false
    private var currentTrack: TrackInfo? = null
    private var currentDoc: LyricsDoc? = null
    private var docVersion = 0
    private var trackOffsetMs = 0
    private var coverBitmap: Bitmap? = null
    private var coverRequestKey: String = ""
    private var lastEventArtUri: String? = null
    private var lastEventArtBytes: ByteArray? = null
    private var loadJob: Job? = null
    private var coverJob: Job? = null
    private var lastEditMode = false
    private var lastPreferredPlayer = ""

    override fun onCreate() {
        super.onCreate()
        app = application as OverlayricsApp
        settingsStore = app.settings
        repository = app.repository
        covers = CoverRepository(
            dir = File(cacheDir, "covers"),
            http = app.http,
            binary = app.http,
            uriBytes = { uri -> readUriBytes(uri) },
        )
        notifications = OverlayNotifications(this).apply { ensureChannel() }
        window = OverlayWindow(this)
        view = LyricsView(this).apply {
            source = { frameSnapshot() }
            editCallbacks = editCallbacks
        }
        monitor = MediaSessionMonitor(
            context = this,
            preferredPlayer = { settingsStore.settings.value.preferredPlayer },
            onPlayers = { players -> OverlayState.players.value = players },
            onNowPlaying = { event -> onNowPlaying(event) },
        )
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        when (intent?.action) {
            ACTION_STOP -> {
                stopSelf()
                return START_NOT_STICKY
            }
            ACTION_TOGGLE_EDIT -> toggleEdit()
            ACTION_RETRY -> retryLyrics(clearNone = true)
            ACTION_RELOAD -> retryLyrics(clearNone = false)
        }
        if (!startForegroundSafely()) return START_NOT_STICKY
        ensureRunning()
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
        coverJob?.cancel()
        scope.cancel()
        monitor.stop()
        window.hide()
        view.release()
        OverlayState.serviceRunning.value = false
        OverlayState.nowPlaying.value = null
        OverlayState.lyrics.value = LyricsUiState.Idle
        OverlayState.players.value = emptyList()
        OverlayState.currentOutput.value = ""
        settingsStore.setActiveContext("", "")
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
                notifications.build(OverlayState.nowPlaying.value, settingsStore.settings.value.editMode),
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
        lastEditMode = settingsStore.settings.value.editMode
        lastPreferredPlayer = settingsStore.settings.value.preferredPlayer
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
        scope.launch {
            settingsStore.sources.collect { sources -> onSourcesChanged(sources) }
        }
        updateNotification()
        refreshWindowLayout()
        view.refresh()
    }

    private fun refreshWindowLayout() {
        if (!window.isAttached) return
        val settings = settingsStore.settings.value
        val screen = window.screenSize()
        val density = window.densityValue
        val widthPx = OverlayMetrics.widthPx(settings, screen.x, density)
        val heightPx = OverlayMetrics.heightPx(settings, widthPx, density)
        window.update(settings, widthPx, heightPx)
    }

    private fun frameSnapshot(): LyricsView.Snapshot {
        val settings = settingsStore.settings.value
        val track = currentTrack
        val doc = currentDoc
        val state = OverlayState.lyrics.value
        val hidden = (settings.hideOnPause && track != null && !clock.isPlaying) ||
            (settings.hideWithoutLyrics && doc == null)
        return LyricsView.Snapshot(
            doc = doc,
            docVersion = docVersion,
            positionMs = clock.positionMs() + settings.offsetMs + trackOffsetMs,
            playing = clock.isPlaying,
            settings = settings,
            state = state,
            title = track?.title,
            artist = track?.artist,
            cover = coverBitmap,
            hidden = hidden,
        )
    }

    private fun onSettingsChanged(settings: OverlaySettings) {
        if (settings.editMode != lastEditMode) {
            lastEditMode = settings.editMode
            updateNotification()
        }
        if (settings.preferredPlayer != lastPreferredPlayer) {
            lastPreferredPlayer = settings.preferredPlayer
            monitor.reconsider()
        }
        refreshWindowLayout()
        view.refresh()
    }

    private fun onSourcesChanged(sources: SourceSettings) {
        if (!running) return
        val track = currentTrack ?: return
        val key = TextMatch.offsetKey(track)
        if (settingsStore.manualChoice(key) != null) return
        launchLoad(track, clearNone = false)
    }

    private fun onNowPlaying(event: NowPlaying?) {
        if (event == null) {
            loadJob?.cancel()
            coverJob?.cancel()
            currentTrack = null
            currentDoc = null
            docVersion++
            trackOffsetMs = 0
            coverBitmap = null
            coverRequestKey = ""
            lastEventArtUri = null
            lastEventArtBytes = null
            clock.reset()
            OverlayState.nowPlaying.value = null
            OverlayState.lyrics.value = LyricsUiState.Idle
            OverlayState.currentOutput.value = ""
            settingsStore.setActiveContext("", "")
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
            lastEventArtUri = event.artUri ?: lastEventArtUri
            lastEventArtBytes = event.artBytes ?: lastEventArtBytes
            // La pochette peut arriver après les métadonnées du morceau : on la charge alors.
            val artKey = artKey(event)
            if (coverBitmap == null && artKey.isNotEmpty() && artKey != coverRequestKey) {
                launchCover(track, event)
            }
            clock.update(event.playing, event.positionMs, event.speed, event.durationMs)
            if (event.playerPackage.isNotEmpty() && event.playerPackage != OverlayState.currentOutput.value) {
                settingsStore.setActiveContext(event.playerPackage, TextMatch.offsetKey(track))
                trackOffsetMs = settingsStore.trackOffset(TextMatch.offsetKey(track))
                OverlayState.currentOutput.value = event.playerPackage
            }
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
        val key = TextMatch.offsetKey(track)
        trackOffsetMs = settingsStore.trackOffset(key)
        OverlayState.currentOutput.value = event.playerPackage
        settingsStore.setActiveContext(event.playerPackage, key)
        trackOffsetMs = settingsStore.trackOffset(key)
        lastEventArtUri = event.artUri
        lastEventArtBytes = event.artBytes
        coverBitmap = null
        coverRequestKey = artKey(event)
        currentDoc = null
        docVersion++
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
        launchCover(track, event)
        launchLoad(track, clearNone = false)
    }

    private fun artKey(event: NowPlaying): String = when {
        event.artUri != null -> "uri:" + event.artUri
        event.artBytes != null -> "bytes:" + event.artBytes.size + ":" + event.artBytes.contentHashCode()
        else -> ""
    }

    private fun launchCover(track: TrackInfo, event: NowPlaying) {
        coverRequestKey = artKey(event)
        coverJob?.cancel()
        coverJob = scope.launch {
            val bmp = withContext(Dispatchers.IO) {
                val cover = covers.load(track, event.artUri, event.artBytes) ?: return@withContext null
                decodeCover(cover.bytes)
            }
            if (currentTrack?.identity != track.identity) return@launch
            coverBitmap = bmp
            if (running) view.refresh()
        }
    }

    private fun decodeCover(bytes: ByteArray): Bitmap? {
        return try {
            val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
            BitmapFactory.decodeByteArray(bytes, 0, bytes.size, bounds)
            val maxDim = maxOf(bounds.outWidth, bounds.outHeight)
            var sample = 1
            while (maxDim / sample > 720) sample *= 2
            val opts = BitmapFactory.Options().apply { inSampleSize = sample }
            BitmapFactory.decodeByteArray(bytes, 0, bytes.size, opts)
        } catch (_: Exception) {
            null
        } catch (_: OutOfMemoryError) {
            null
        }
    }

    private fun readUriBytes(uri: String): ByteArray? {
        return try {
            contentResolver.openInputStream(Uri.parse(uri))?.use { input ->
                val out = java.io.ByteArrayOutputStream()
                val buf = ByteArray(16 * 1024)
                var total = 0
                while (true) {
                    val n = input.read(buf)
                    if (n < 0) break
                    total += n
                    if (total > CoverRepository.MAX_COVER_BYTES) return null
                    out.write(buf, 0, n)
                }
                out.toByteArray()
            }
        } catch (_: Exception) {
            null
        }
    }

    /** Relance la recherche de paroles du morceau courant. */
    private fun retryLyrics(clearNone: Boolean) {
        val track = currentTrack ?: return
        if (!running) return
        val key = TextMatch.offsetKey(track)
        if (clearNone && settingsStore.manualChoice(key) == ManualChoice.NONE) {
            settingsStore.setManualChoice(key, null)
        }
        currentDoc = null
        docVersion++
        OverlayState.lyrics.value = LyricsUiState.Loading
        refreshWindowLayout()
        view.refresh()
        launchLoad(track, clearNone = false)
    }

    private fun launchLoad(track: TrackInfo, clearNone: Boolean) {
        loadJob?.cancel()
        val key = TextMatch.offsetKey(track)
        val sources = settingsStore.sources.value
        val choice = settingsStore.manualChoice(key)
        loadJob = scope.launch {
            val result = withContext(Dispatchers.IO) {
                when (choice) {
                    ManualChoice.NONE -> {
                        if (clearNone) {
                            settingsStore.setManualChoice(key, null)
                            repository.load(track, sources)
                        } else {
                            LyricsResult.NotFound
                        }
                    }
                    ManualChoice.MANUAL -> {
                        repository.loadManual(track) ?: run {
                            settingsStore.setManualChoice(key, null)
                            repository.load(track, sources)
                        }
                    }
                    null -> repository.load(track, sources)
                }
            }
            applyResult(track, result)
        }
    }

    private fun applyResult(track: TrackInfo, result: LyricsResult) {
        if (currentTrack?.identity != track.identity) return
        when (result) {
            is LyricsResult.Found -> {
                currentDoc = result.doc
                docVersion++
                OverlayState.lyrics.value = if (result.doc.instrumentalOnly) {
                    LyricsUiState.Instrumental
                } else {
                    LyricsUiState.Ready(result.doc.sourceLabel, result.doc.sync, result.cached)
                }
            }
            LyricsResult.NotFound -> {
                currentDoc = null
                docVersion++
                OverlayState.lyrics.value = LyricsUiState.NotFound
            }
            is LyricsResult.Failed -> {
                currentDoc = null
                docVersion++
                OverlayState.lyrics.value = LyricsUiState.Error(result.message)
            }
        }
        if (running) {
            refreshWindowLayout()
            view.refresh()
        }
    }

    private fun toggleEdit() {
        settingsStore.update { it.copy(editMode = !it.editMode) }
    }

    private val editCallbacks = object : LyricsView.EditCallbacks {
        override fun onMoveBy(dxLogical: Float, dyLogical: Float) {
            val settings = settingsStore.settings.value
            val (w, h) = window.size
            val (x, y) = window.position
            val s = w / settings.style.defaultWidth()
            val screen = window.screenSize()
            val nx = x + (dxLogical * s).toInt()
            val ny = y + (dyLogical * s).toInt()
            val (px, py) = window.moveTo(nx, ny, w, h)
            val (fx, fy) = OverlayGeometry.fractionsFrom(settings, screen.x, screen.y, w, h, px, py)
            settingsStore.update {
                it.copy(position = OverlayPosition.CUSTOM, customXFraction = fx, customYFraction = fy)
            }
        }

        override fun onResizeBy(dwLogical: Float, dhLogical: Float) {
            val settings = settingsStore.settings.value
            val (w, h) = window.size
            val s = w / settings.style.defaultWidth()
            val density = window.densityValue
            val newW = ((w + dwLogical * s) / density).coerceIn(OverlaySettings.MIN_WIDTH_DP, OverlaySettings.MAX_WIDTH_DP)
            val newH = ((h + dhLogical * s) / density).coerceIn(OverlaySettings.MIN_HEIGHT_DP, OverlaySettings.MAX_HEIGHT_DP)
            settingsStore.update { it.copy(widthDp = newW, heightDp = newH) }
        }

        override fun onFontScale(factor: Float) {
            settingsStore.update { it.copy(fontSizePx = it.fontSizePx * factor) }
        }
    }

    private fun updateNotification() {
        if (running) {
            notifications.update(OverlayState.nowPlaying.value, settingsStore.settings.value.editMode)
        }
    }

    companion object {
        const val ACTION_START = "io.github.matheotaku4.overlayrics.action.START"
        const val ACTION_STOP = "io.github.matheotaku4.overlayrics.action.STOP"
        const val ACTION_RETRY = "io.github.matheotaku4.overlayrics.action.RETRY"
        const val ACTION_RELOAD = "io.github.matheotaku4.overlayrics.action.RELOAD"
        const val ACTION_TOGGLE_EDIT = "io.github.matheotaku4.overlayrics.action.TOGGLE_EDIT"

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

        private fun send(context: Context, action: String) {
            try {
                context.startService(Intent(context, OverlayService::class.java).setAction(action))
            } catch (_: Exception) {
                // Service arrêté ou démarrage refusé.
            }
        }

        /** Relance la recherche de paroles du morceau courant. */
        fun retry(context: Context) = send(context, ACTION_RETRY)

        /** Recharge les paroles du morceau courant (choix manuel, source, import). */
        fun reload(context: Context) = send(context, ACTION_RELOAD)

        /** Active ou quitte le mode édition de l'overlay. */
        fun toggleEdit(context: Context) = send(context, ACTION_TOGGLE_EDIT)

        fun stop(context: Context) {
            try {
                context.stopService(Intent(context, OverlayService::class.java))
            } catch (_: Exception) {
                // Service déjà arrêté.
            }
        }
    }
}
