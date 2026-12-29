package io.github.matheotaku4.overlayrics

import io.github.matheotaku4.overlayrics.data.OverlayAnchor
import io.github.matheotaku4.overlayrics.data.OverlaySettings
import io.github.matheotaku4.overlayrics.data.OverlayStyle
import io.github.matheotaku4.overlayrics.data.TrackOffsets
import io.github.matheotaku4.overlayrics.lyrics.LyricLine
import io.github.matheotaku4.overlayrics.lyrics.LyricWord
import io.github.matheotaku4.overlayrics.lyrics.LyricsCache
import io.github.matheotaku4.overlayrics.lyrics.LyricsDoc
import io.github.matheotaku4.overlayrics.lyrics.SyncLevel
import io.github.matheotaku4.overlayrics.overlay.OverlayGeometry
import io.github.matheotaku4.overlayrics.overlay.OverlayMetrics
import io.github.matheotaku4.overlayrics.overlay.Pulse
import io.github.matheotaku4.overlayrics.overlay.ScrollController
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class OverlayCoreTest {
    @Test
    fun scrollControllerInterpolatesAndSnaps() {
        val scroll = ScrollController(durationMs = 450L)
        scroll.snapTo(2f)
        assertEquals(2f, scroll.valueAt(0L), 0.0001f)
        assertFalse(scroll.isAnimating(0L))

        scroll.animateTo(3f, nowMs = 1_000L)
        assertEquals(2f, scroll.valueAt(1_000L), 0.0001f)
        // À mi-durée : décélération quadratique -> 75 % du chemin.
        assertEquals(2.75f, scroll.valueAt(1_225L), 0.0001f)
        assertTrue(scroll.isAnimating(1_225L))
        assertEquals(3f, scroll.valueAt(1_450L), 0.0001f)
        assertFalse(scroll.isAnimating(1_450L))
    }

    @Test
    fun scrollControllerRetargetsFromCurrentValue() {
        val scroll = ScrollController(durationMs = 450L)
        scroll.snapTo(0f)
        scroll.animateTo(10f, nowMs = 0L)
        // Mi-parcours : 75 % de 10 = 7,5.
        assertEquals(7.5f, scroll.valueAt(225L), 0.0001f)
        // Nouvelle cible : repart de 7,5 vers 2 sur 450 ms.
        scroll.animateTo(2f, nowMs = 225L)
        assertEquals(7.5f, scroll.valueAt(225L), 0.0001f)
        assertEquals(3.375f, scroll.valueAt(450L), 0.0001f)
        // Même cible redemandée : l'animation en cours n'est pas relancée.
        scroll.animateTo(2f, nowMs = 300L)
        assertEquals(2f, scroll.valueAt(675L), 0.0001f)
        assertFalse(scroll.isAnimating(675L))
    }

    @Test
    fun pulseStaysInRangeAndRespectsReducedMotion() {
        // sinusoïde : 0,725 au début, 1 au quart de période, 0,45 aux trois quarts.
        assertEquals(0.725f, Pulse.alpha(0L, reduceMotion = false), 0.001f)
        assertEquals(1f, Pulse.alpha((Pulse.PERIOD_MS / 4.0).toLong(), reduceMotion = false), 0.001f)
        assertEquals(0.45f, Pulse.alpha((Pulse.PERIOD_MS * 3.0 / 4.0).toLong(), reduceMotion = false), 0.001f)
        assertEquals(0.85f, Pulse.alpha(123L, reduceMotion = true), 0.0001f)
        // Temps négatif : ramené au début de la pulsation.
        assertEquals(0.725f, Pulse.alpha(-500L, reduceMotion = false), 0.001f)
    }

    @Test
    fun geometryResolvesAnchors() {
        assertEquals(72, OverlayGeometry.resolveTop(2400, 400, OverlayAnchor.TOP, 72, 96))
        assertEquals(1000, OverlayGeometry.resolveTop(2400, 400, OverlayAnchor.CENTER, 72, 96))
        assertEquals(1904, OverlayGeometry.resolveTop(2400, 400, OverlayAnchor.BOTTOM, 72, 96))
        // Fenêtre plus haute que l'écran : ramenée en haut, jamais négative.
        assertEquals(0, OverlayGeometry.resolveTop(300, 400, OverlayAnchor.BOTTOM, 72, 96))
    }

    @Test
    fun geometryResolvesWidthAndLeft() {
        assertEquals(1056, OverlayGeometry.resolveWidth(1080, 12, 1920))
        assertEquals(1920, OverlayGeometry.resolveWidth(2400, 12, 1920))
        assertEquals(1, OverlayGeometry.resolveWidth(100, 60, 1920))
        assertEquals(12, OverlayGeometry.resolveLeft(1080, 1056))
        assertEquals(0, OverlayGeometry.resolveLeft(1080, 1200))
    }

    @Test
    fun settingsClampOutOfRangeValues() {
        val defaults = OverlaySettings()
        assertEquals(OverlayStyle.KARAOKE, defaults.style)
        assertEquals(OverlayAnchor.BOTTOM, defaults.anchor)
        assertEquals(22f, defaults.fontSizeSp, 0.0001f)

        val clamped = OverlaySettings(
            fontSizeSp = 500f,
            opacity = 5f,
            backgroundOpacity = 4f,
            offsetMs = 99_999,
        ).clamped()
        assertEquals(OverlaySettings.MAX_FONT_SP, clamped.fontSizeSp, 0.0001f)
        assertEquals(1f, clamped.opacity, 0.0001f)
        assertEquals(OverlaySettings.MAX_BACKGROUND, clamped.backgroundOpacity, 0.0001f)
        assertEquals(OverlaySettings.MAX_OFFSET_MS, clamped.offsetMs)

        val low = OverlaySettings(
            fontSizeSp = -3f,
            opacity = 0.01f,
            backgroundOpacity = -1f,
            offsetMs = -99_999,
        ).clamped()
        assertEquals(OverlaySettings.MIN_FONT_SP, low.fontSizeSp, 0.0001f)
        assertEquals(OverlaySettings.MIN_OPACITY, low.opacity, 0.0001f)
        assertEquals(0f, low.backgroundOpacity, 0.0001f)
        assertEquals(OverlaySettings.MIN_OFFSET_MS, low.offsetMs)

        val nan = OverlaySettings(fontSizeSp = Float.NaN, opacity = Float.NaN).clamped()
        assertEquals(OverlaySettings.DEFAULT_FONT_SP, nan.fontSizeSp, 0.0001f)
        assertEquals(0.97f, nan.opacity, 0.0001f)
    }

    @Test
    fun enumIdsFallBackToDefaults() {
        assertEquals(OverlayStyle.SCROLL, OverlayStyle.fromId("scroll"))
        assertEquals(OverlayStyle.KARAOKE, OverlayStyle.fromId("unknown"))
        assertEquals(OverlayStyle.KARAOKE, OverlayStyle.fromId(null))
        assertEquals(OverlayAnchor.TOP, OverlayAnchor.fromId("top"))
        assertEquals(OverlayAnchor.BOTTOM, OverlayAnchor.fromId("left"))
    }

    @Test
    fun trackOffsetsRoundTripAndRemoveZero() {
        assertTrue(TrackOffsets.decode(null).isEmpty())
        assertTrue(TrackOffsets.decode("not json").isEmpty())
        assertTrue(TrackOffsets.decode("{\"a\":0}").isEmpty())

        var map = TrackOffsets.withOffset(emptyMap(), "killer queen|queen", 150)
        map = TrackOffsets.withOffset(map, "bohemian rhapsody|queen", -50)
        val decoded = TrackOffsets.decode(TrackOffsets.encode(map))
        assertEquals(150, decoded["killer queen|queen"])
        assertEquals(-50, decoded["bohemian rhapsody|queen"])

        val removed = TrackOffsets.withOffset(map, "killer queen|queen", 0)
        assertFalse(removed.containsKey("killer queen|queen"))
        assertEquals(1, removed.size)
    }

    @Test
    fun trackOffsetsAreCapped() {
        var map = emptyMap<String, Int>()
        for (i in 0 until TrackOffsets.MAX_ENTRIES + 15) {
            map = TrackOffsets.withOffset(map, "track-$i", 50 + i)
        }
        assertEquals(TrackOffsets.MAX_ENTRIES, map.size)
        assertTrue(map.containsKey("track-${TrackOffsets.MAX_ENTRIES + 14}"))
        assertFalse(map.containsKey("track-0"))
    }

    @Test
    fun lyricsCacheRoundTrip() {
        val doc = LyricsDoc(
            sync = SyncLevel.WORD,
            lines = listOf(
                LyricLine(
                    startMs = 1_000L,
                    endMs = 3_000L,
                    text = "Hello world",
                    words = listOf(
                        LyricWord("Hello", 1_000L, 1_800L),
                        LyricWord("world", 1_800L, 3_000L),
                    ),
                ),
            ),
            sourceId = "lrcred",
            sourceLabel = "lrc.red",
            credit = "Lyrics from lrc.red",
            title = "Titre « spécial » \uD83C\uDFB5",
            artist = "Artiste",
            album = "Album",
            durationMs = 181_000L,
        )
        val decoded = LyricsCache.decode(LyricsCache.encode(doc))
        assertEquals(doc, decoded)
    }

    @Test
    fun lyricsCacheRejectsCorruptOrEmptyDocs() {
        assertNull(LyricsCache.decode("not json"))
        assertNull(LyricsCache.decode("{}"))
        assertNull(LyricsCache.decode("""{"sync":"BOGUS","lines":[]}"""))
        val empty = LyricsDoc(sync = SyncLevel.LINE, lines = emptyList())
        assertNull(LyricsCache.decode(LyricsCache.encode(empty)))
    }

    @Test
    fun overlayMetricsMatchBetweenWindowAndPreview() {
        // Fenêtre réelle : pixels = sp × fontScale × facteur + 4 dp.
        assertEquals(22f * 5.8f + 4f, OverlayMetrics.heightDp(22f, OverlayStyle.SCROLL, false, 1f), 0.0001f)
        assertEquals(22f * 4.11f + 4f, OverlayMetrics.heightDp(22f, OverlayStyle.KARAOKE, true, 1f), 0.0001f)
        assertEquals(259, OverlayMetrics.heightPx(44f, OverlayStyle.SCROLL, false, density = 1f))
        assertEquals(4 + 44 * 6.26f, OverlayMetrics.heightPx(44f, OverlayStyle.SCROLL, true, density = 1f).toFloat(), 0.5f)
        // Même résultat en pixels pour la même taille effective (densité 2, fontScale 1).
        val dp = OverlayMetrics.heightDp(22f, OverlayStyle.KARAOKE, false, 1f)
        assertEquals(OverlayMetrics.heightPx(44f, OverlayStyle.KARAOKE, false, density = 2f).toFloat(), dp * 2f, 1.01f)
        assertEquals(2.85f, OverlayMetrics.contentFactor(OverlayStyle.KARAOKE), 0.0001f)
        assertEquals(5.0f, OverlayMetrics.contentFactor(OverlayStyle.SCROLL), 0.0001f)
    }

    @Test
    fun instrumentalOnlyDocSurvivesCache() {
        val doc = LyricsDoc(
            sync = SyncLevel.PLAIN,
            lines = emptyList(),
            instrumentalOnly = true,
            sourceId = "lrclib",
            sourceLabel = "LRCLIB",
            durationMs = 200_000L,
        )
        assertEquals(doc, LyricsCache.decode(LyricsCache.encode(doc)))
    }
}
