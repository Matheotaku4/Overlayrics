package io.github.matheotaku4.overlayrics.data

import android.content.Context
import android.content.SharedPreferences
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/**
 * Réglages persistants (SharedPreferences) exposés en StateFlow : overlay,
 * sources de paroles, choix manuels, décalages par morceau et décalages
 * appris par lecteur. Toutes les écritures passent par les méthodes de cette
 * classe pour garder bornes et cohérence.
 */
class SettingsStore(context: Context) {
    private val prefs: SharedPreferences = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

    private val _settings = MutableStateFlow(read())
    val settings: StateFlow<OverlaySettings> = _settings.asStateFlow()

    private val _sources = MutableStateFlow(readSources())
    val sources: StateFlow<SourceSettings> = _sources.asStateFlow()

    /** Incrémenté à chaque changement des décalages (par morceau ou appris). */
    private val _trackOffsetRevision = MutableStateFlow(0)
    val trackOffsetRevision: StateFlow<Int> = _trackOffsetRevision.asStateFlow()

    /** Incrémenté à chaque changement des choix manuels de paroles. */
    private val _manualRevision = MutableStateFlow(0)
    val manualRevision: StateFlow<Int> = _manualRevision.asStateFlow()

    /** Lecteur (paquet de la session média) et morceau courants, tenus par le service. */
    var activeOutput: String = ""
        private set
    var activeTrackKey: String = ""
        private set

    fun update(transform: (OverlaySettings) -> OverlaySettings) {
        val previous = _settings.value
        val next = transform(previous).clamped()
        if (next == previous) return
        write(next)
        _settings.value = next
        val oldAuto = previous.autoOffset
        if (!oldAuto && next.autoOffset) latchLearned()
    }

    // ------------------------------------------------------------- sources

    fun updateSources(transform: (SourceSettings) -> SourceSettings) {
        val transformed = transform(_sources.value)
        val next = transformed.copy(
            order = transformed.order.map { it.trim().lowercase() }.filter { it in SourceSettings.KNOWN }.distinct(),
        )
        if (next == _sources.value) return
        prefs.edit()
            .putString(KEY_SOURCES_ORDER, next.order.joinToString(","))
            .putString(KEY_BETTERLYRICS_KEY, next.betterLyricsApiKey.trim())
            .apply()
        _sources.value = next
    }

    private fun readSources(): SourceSettings = SourceSettings(
        order = prefs.getString(KEY_SOURCES_ORDER, null)
            ?.split(',')
            ?.map { it.trim().lowercase() }
            ?.filter { it in SourceSettings.KNOWN }
            ?.distinct()
            ?: SourceSettings.DEFAULT_ORDER,
        betterLyricsApiKey = prefs.getString(KEY_BETTERLYRICS_KEY, "").orEmpty(),
    )

    // ------------------------------------------------------ décalages morceau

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
        if (next != 0) forgetCurrentTrackSample()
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

    // ------------------------------------------------------ décalages appris

    private fun readLearning(): Map<String, Map<String, Int>> =
        OffsetLearning.decode(prefs.getString(KEY_LEARNED_OFFSETS, null))

    private fun writeLearning(map: Map<String, Map<String, Int>>) {
        prefs.edit().putString(KEY_LEARNED_OFFSETS, OffsetLearning.encode(map)).apply()
        _trackOffsetRevision.value++
    }

    /** Valeur apprise pour un lecteur, ou null si elle n'est pas encore active. */
    fun learnedValue(output: String): Int? = OffsetLearning.learnedValue(readLearning(), output)

    /** Nombre de morceaux observés pour un lecteur (3 requis pour apprendre). */
    fun learnedTracks(output: String): Int = OffsetLearning.trackCount(readLearning(), output)

    fun resetLearned(output: String) {
        if (output.isBlank()) return
        val map = readLearning().toMutableMap()
        if (map.remove(output.trim()) == null) return
        writeLearning(map)
    }

    /**
     * Le service signale le lecteur et le morceau courants. Au changement de
     * morceau ou de lecteur, la valeur apprise du lecteur remplace le décalage
     * global (jamais ajoutée en plus), comme sur le bureau.
     */
    fun setActiveContext(output: String, trackKey: String) {
        val out = output.trim()
        val changed = out != activeOutput || trackKey != activeTrackKey
        activeOutput = out
        activeTrackKey = trackKey
        if (changed) latchLearned()
    }

    private fun latchLearned() {
        val output = activeOutput
        if (output.isEmpty()) return
        val value = learnedValue(output) ?: return
        if (_settings.value.offsetMs != value) {
            val next = _settings.value.copy(offsetMs = value).clamped()
            write(next)
            _settings.value = next
        }
    }

    /**
     * Changement manuel du décalage global : la valeur résultante est retenue
     * comme échantillon du morceau courant pour le lecteur courant (si
     * l'apprentissage est activé et qu'aucun décalage par morceau n'existe).
     */
    fun adjustGlobalOffset(deltaMs: Int) {
        val previous = _settings.value
        val next = previous.copy(offsetMs = previous.offsetMs + deltaMs).clamped()
        if (next.offsetMs == previous.offsetMs) return
        write(next)
        _settings.value = next
        val output = activeOutput
        val key = activeTrackKey
        if (!next.autoOffset || output.isEmpty() || key.isEmpty()) return
        if (trackOffset(key) != 0) return
        val map = OffsetLearning.record(readLearning(), output, key, next.offsetMs)
        writeLearning(map)
    }

    private fun forgetCurrentTrackSample() {
        val output = activeOutput
        val key = activeTrackKey
        if (output.isEmpty() || key.isEmpty()) return
        val before = readLearning()
        val after = OffsetLearning.removeTrack(before, output, key)
        if (after != before) writeLearning(after)
    }

    // ---------------------------------------------------------- choix manuels

    fun manualChoice(trackKey: String): ManualChoice? {
        if (trackKey.isEmpty()) return null
        return ManualChoices.decode(prefs.getString(KEY_MANUAL_CHOICES, null))[trackKey]
    }

    fun setManualChoice(trackKey: String, choice: ManualChoice?) {
        if (trackKey.isEmpty()) return
        val map = ManualChoices.withChoice(
            ManualChoices.decode(prefs.getString(KEY_MANUAL_CHOICES, null)),
            trackKey,
            choice,
        )
        prefs.edit().putString(KEY_MANUAL_CHOICES, ManualChoices.encode(map)).apply()
        _manualRevision.value++
    }

    // --------------------------------------------------------------- lecture

    private fun read(): OverlaySettings {
        val defaults = OverlaySettings()
        return OverlaySettings(
            style = OverlayStyle.fromId(prefs.getString(KEY_STYLE, defaults.style.id)),
            position = OverlayPosition.fromId(
                prefs.getString(KEY_POSITION, null) ?: legacyAnchor(prefs.getString(KEY_ANCHOR, null)),
            ),
            customXFraction = prefs.getFloat(KEY_CUSTOM_X, defaults.customXFraction),
            customYFraction = prefs.getFloat(KEY_CUSTOM_Y, defaults.customYFraction),
            marginX = prefs.getInt(KEY_MARGIN_X, defaults.marginX),
            marginY = prefs.getInt(KEY_MARGIN_Y, defaults.marginY),
            widthDp = optionalFloat(prefs, KEY_WIDTH_DP),
            heightDp = optionalFloat(prefs, KEY_HEIGHT_DP),
            fontFamily = prefs.getString(KEY_FONT_FAMILY, defaults.fontFamily).orEmpty(),
            fontSizePx = readFontSizePx(defaults),
            lineHeight = prefs.getFloat(KEY_LINE_HEIGHT, defaults.lineHeight),
            opacity = prefs.getFloat(KEY_OPACITY, defaults.opacity),
            background = prefs.getBoolean(KEY_BACKGROUND_ON, defaults.background),
            backgroundOpacity = prefs.getFloat(KEY_BACKGROUND, defaults.backgroundOpacity),
            radius = prefs.getFloat(KEY_RADIUS, defaults.radius),
            outline = prefs.getBoolean(KEY_OUTLINE, defaults.outline),
            outlineWidth = prefs.getFloat(KEY_OUTLINE_WIDTH, defaults.outlineWidth),
            showCover = prefs.getBoolean(KEY_SHOW_COVER, defaults.showCover),
            showCredit = prefs.getBoolean(KEY_SHOW_CREDIT, defaults.showCredit),
            showInstrumental = prefs.getBoolean(KEY_SHOW_INSTRUMENTAL, defaults.showInstrumental),
            showTrackInfo = prefs.getBoolean(KEY_SHOW_TRACK_INFO, defaults.showTrackInfo),
            instrumentalGapMs = prefs.getInt(KEY_GAP_MS, defaults.instrumentalGapMs),
            hideOnPause = prefs.getBoolean(KEY_HIDE_ON_PAUSE, defaults.hideOnPause),
            hideWithoutLyrics = prefs.getBoolean(KEY_HIDE_WITHOUT_LYRICS, defaults.hideWithoutLyrics),
            autoOffset = prefs.getBoolean(KEY_AUTO_OFFSET, defaults.autoOffset),
            offsetMs = prefs.getInt(KEY_OFFSET, defaults.offsetMs),
            fpsLimit = prefs.getInt(KEY_FPS_LIMIT, defaults.fpsLimit),
            preferredPlayer = prefs.getString(KEY_PREFERRED_PLAYER, defaults.preferredPlayer).orEmpty(),
            reduceMotion = prefs.getBoolean(KEY_REDUCE_MOTION, defaults.reduceMotion),
            editMode = false,
        ).clamped()
    }

    /** Migration : l'ancienne taille en sp (22 par défaut) devient la taille bureau (× 2 = 44 px). */
    private fun readFontSizePx(defaults: OverlaySettings): Float {
        if (prefs.contains(KEY_FONT_SIZE_PX)) return prefs.getFloat(KEY_FONT_SIZE_PX, defaults.fontSizePx)
        if (prefs.contains(KEY_FONT_SIZE)) {
            return prefs.getFloat(KEY_FONT_SIZE, 22f) * 2f
        }
        return defaults.fontSizePx
    }

    private fun legacyAnchor(anchor: String?): String? = when (anchor) {
        "top" -> OverlayPosition.TOP_CENTER.id
        "center" -> OverlayPosition.CENTER.id
        "bottom" -> OverlayPosition.BOTTOM_CENTER.id
        else -> null
    }

    private fun optionalFloat(prefs: SharedPreferences, key: String): Float? {
        if (!prefs.contains(key)) return null
        val v = prefs.getFloat(key, Float.NaN)
        return if (v.isFinite()) v else null
    }

    private fun write(s: OverlaySettings) {
        val edit = prefs.edit()
            .putString(KEY_STYLE, s.style.id)
            .putString(KEY_POSITION, s.position.id)
            .putFloat(KEY_CUSTOM_X, s.customXFraction)
            .putFloat(KEY_CUSTOM_Y, s.customYFraction)
            .putInt(KEY_MARGIN_X, s.marginX)
            .putInt(KEY_MARGIN_Y, s.marginY)
            .putString(KEY_FONT_FAMILY, s.fontFamily)
            .putFloat(KEY_FONT_SIZE_PX, s.fontSizePx)
            .putFloat(KEY_LINE_HEIGHT, s.lineHeight)
            .putFloat(KEY_OPACITY, s.opacity)
            .putBoolean(KEY_BACKGROUND_ON, s.background)
            .putFloat(KEY_BACKGROUND, s.backgroundOpacity)
            .putFloat(KEY_RADIUS, s.radius)
            .putBoolean(KEY_OUTLINE, s.outline)
            .putFloat(KEY_OUTLINE_WIDTH, s.outlineWidth)
            .putBoolean(KEY_SHOW_COVER, s.showCover)
            .putBoolean(KEY_SHOW_CREDIT, s.showCredit)
            .putBoolean(KEY_SHOW_INSTRUMENTAL, s.showInstrumental)
            .putBoolean(KEY_SHOW_TRACK_INFO, s.showTrackInfo)
            .putInt(KEY_GAP_MS, s.instrumentalGapMs)
            .putBoolean(KEY_HIDE_ON_PAUSE, s.hideOnPause)
            .putBoolean(KEY_HIDE_WITHOUT_LYRICS, s.hideWithoutLyrics)
            .putBoolean(KEY_AUTO_OFFSET, s.autoOffset)
            .putInt(KEY_OFFSET, s.offsetMs)
            .putInt(KEY_FPS_LIMIT, s.fpsLimit)
            .putString(KEY_PREFERRED_PLAYER, s.preferredPlayer)
            .putBoolean(KEY_REDUCE_MOTION, s.reduceMotion)
        if (s.widthDp != null) edit.putFloat(KEY_WIDTH_DP, s.widthDp) else edit.remove(KEY_WIDTH_DP)
        if (s.heightDp != null) edit.putFloat(KEY_HEIGHT_DP, s.heightDp) else edit.remove(KEY_HEIGHT_DP)
        edit.apply()
    }

    companion object {
        private const val PREFS = "overlayrics_settings"
        private const val KEY_STYLE = "style"
        private const val KEY_POSITION = "position"
        private const val KEY_ANCHOR = "anchor"
        private const val KEY_CUSTOM_X = "custom_x"
        private const val KEY_CUSTOM_Y = "custom_y"
        private const val KEY_MARGIN_X = "margin_x"
        private const val KEY_MARGIN_Y = "margin_y"
        private const val KEY_WIDTH_DP = "width_dp"
        private const val KEY_HEIGHT_DP = "height_dp"
        private const val KEY_FONT_FAMILY = "font_family"
        private const val KEY_FONT_SIZE = "font_size_sp"
        private const val KEY_FONT_SIZE_PX = "font_size_px"
        private const val KEY_LINE_HEIGHT = "line_height"
        private const val KEY_OPACITY = "opacity"
        private const val KEY_BACKGROUND_ON = "background_on"
        private const val KEY_BACKGROUND = "background_opacity"
        private const val KEY_RADIUS = "radius"
        private const val KEY_OUTLINE = "outline"
        private const val KEY_OUTLINE_WIDTH = "outline_width"
        private const val KEY_SHOW_COVER = "show_cover"
        private const val KEY_SHOW_CREDIT = "show_credit"
        private const val KEY_SHOW_INSTRUMENTAL = "show_instrumental"
        private const val KEY_SHOW_TRACK_INFO = "show_track_info"
        private const val KEY_GAP_MS = "instrumental_gap_ms"
        private const val KEY_HIDE_ON_PAUSE = "hide_on_pause"
        private const val KEY_HIDE_WITHOUT_LYRICS = "hide_without_lyrics"
        private const val KEY_AUTO_OFFSET = "auto_offset"
        private const val KEY_OFFSET = "offset_ms"
        private const val KEY_FPS_LIMIT = "fps_limit"
        private const val KEY_PREFERRED_PLAYER = "preferred_player"
        private const val KEY_REDUCE_MOTION = "reduce_motion"
        private const val KEY_TRACK_OFFSETS = "track_offsets"
        private const val KEY_LEARNED_OFFSETS = "learned_offsets"
        private const val KEY_MANUAL_CHOICES = "manual_choices"
        private const val KEY_SOURCES_ORDER = "sources_order"
        private const val KEY_BETTERLYRICS_KEY = "betterlyrics_api_key"
    }
}
