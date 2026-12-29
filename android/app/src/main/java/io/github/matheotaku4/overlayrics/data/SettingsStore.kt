package io.github.matheotaku4.overlayrics.data

import android.content.Context
import android.content.SharedPreferences
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/**
 * Réglages persistants (SharedPreferences) exposés en StateFlow, plus les
 * décalages par morceau. Toutes les écritures passent par [update],
 * [adjustTrackOffset] ou [resetTrackOffset] pour garder bornes et cohérence.
 */
class SettingsStore(context: Context) {
    private val prefs: SharedPreferences = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

    private val _settings = MutableStateFlow(read())
    val settings: StateFlow<OverlaySettings> = _settings.asStateFlow()

    /** Incrémenté à chaque changement des décalages par morceau (non observés par [settings]). */
    private val _trackOffsetRevision = MutableStateFlow(0)
    val trackOffsetRevision: StateFlow<Int> = _trackOffsetRevision.asStateFlow()

    fun update(transform: (OverlaySettings) -> OverlaySettings) {
        val next = transform(_settings.value).clamped()
        if (next == _settings.value) return
        write(next)
        _settings.value = next
    }

    fun trackOffset(trackKey: String): Int {
        if (trackKey.isEmpty()) return 0
        return TrackOffsets.decode(prefs.getString(KEY_TRACK_OFFSETS, null))[trackKey] ?: 0
    }

    fun adjustTrackOffset(trackKey: String, deltaMs: Int) {
        if (trackKey.isEmpty()) return
        val current = trackOffset(trackKey)
        val next = (current + deltaMs)
            .coerceIn(OverlaySettings.MIN_OFFSET_MS, OverlaySettings.MAX_OFFSET_MS)
        val map = TrackOffsets.withOffset(
            TrackOffsets.decode(prefs.getString(KEY_TRACK_OFFSETS, null)),
            trackKey,
            next,
        )
        prefs.edit().putString(KEY_TRACK_OFFSETS, TrackOffsets.encode(map)).apply()
        _trackOffsetRevision.value++
    }

    fun resetTrackOffset(trackKey: String) {
        if (trackKey.isEmpty()) return
        val map = TrackOffsets.withOffset(
            TrackOffsets.decode(prefs.getString(KEY_TRACK_OFFSETS, null)),
            trackKey,
            0,
        )
        prefs.edit().putString(KEY_TRACK_OFFSETS, TrackOffsets.encode(map)).apply()
        _trackOffsetRevision.value++
    }

    private fun read(): OverlaySettings {
        val defaults = OverlaySettings()
        return OverlaySettings(
            style = OverlayStyle.fromId(prefs.getString(KEY_STYLE, defaults.style.id)),
            anchor = OverlayAnchor.fromId(prefs.getString(KEY_ANCHOR, defaults.anchor.id)),
            fontSizeSp = prefs.getFloat(KEY_FONT_SIZE, defaults.fontSizeSp),
            opacity = prefs.getFloat(KEY_OPACITY, defaults.opacity),
            backgroundOpacity = prefs.getFloat(KEY_BACKGROUND, defaults.backgroundOpacity),
            showCredit = prefs.getBoolean(KEY_SHOW_CREDIT, defaults.showCredit),
            showInstrumental = prefs.getBoolean(KEY_SHOW_INSTRUMENTAL, defaults.showInstrumental),
            reduceMotion = prefs.getBoolean(KEY_REDUCE_MOTION, defaults.reduceMotion),
            hideOnPause = prefs.getBoolean(KEY_HIDE_ON_PAUSE, defaults.hideOnPause),
            offsetMs = prefs.getInt(KEY_OFFSET, defaults.offsetMs),
        ).clamped()
    }

    private fun write(s: OverlaySettings) {
        prefs.edit()
            .putString(KEY_STYLE, s.style.id)
            .putString(KEY_ANCHOR, s.anchor.id)
            .putFloat(KEY_FONT_SIZE, s.fontSizeSp)
            .putFloat(KEY_OPACITY, s.opacity)
            .putFloat(KEY_BACKGROUND, s.backgroundOpacity)
            .putBoolean(KEY_SHOW_CREDIT, s.showCredit)
            .putBoolean(KEY_SHOW_INSTRUMENTAL, s.showInstrumental)
            .putBoolean(KEY_REDUCE_MOTION, s.reduceMotion)
            .putBoolean(KEY_HIDE_ON_PAUSE, s.hideOnPause)
            .putInt(KEY_OFFSET, s.offsetMs)
            .apply()
    }

    companion object {
        private const val PREFS = "overlayrics_settings"
        private const val KEY_STYLE = "style"
        private const val KEY_ANCHOR = "anchor"
        private const val KEY_FONT_SIZE = "font_size_sp"
        private const val KEY_OPACITY = "opacity"
        private const val KEY_BACKGROUND = "background_opacity"
        private const val KEY_SHOW_CREDIT = "show_credit"
        private const val KEY_SHOW_INSTRUMENTAL = "show_instrumental"
        private const val KEY_REDUCE_MOTION = "reduce_motion"
        private const val KEY_HIDE_ON_PAUSE = "hide_on_pause"
        private const val KEY_OFFSET = "offset_ms"
        private const val KEY_TRACK_OFFSETS = "track_offsets"
    }
}
