package io.github.matheotaku4.overlayrics

import io.github.matheotaku4.overlayrics.data.ManualChoice
import io.github.matheotaku4.overlayrics.data.ManualChoices
import io.github.matheotaku4.overlayrics.data.OffsetLearning
import io.github.matheotaku4.overlayrics.data.OverlayPosition
import io.github.matheotaku4.overlayrics.data.OverlaySettings
import io.github.matheotaku4.overlayrics.data.OverlayStyle
import io.github.matheotaku4.overlayrics.data.Preset
import io.github.matheotaku4.overlayrics.data.PresetGroup
import io.github.matheotaku4.overlayrics.data.SourceSettings
import io.github.matheotaku4.overlayrics.data.TrackOffsets
import io.github.matheotaku4.overlayrics.lyrics.LyricLine
import io.github.matheotaku4.overlayrics.lyrics.LyricPart
import io.github.matheotaku4.overlayrics.lyrics.LyricWord
import io.github.matheotaku4.overlayrics.lyrics.LyricsCache
import io.github.matheotaku4.overlayrics.lyrics.LyricsDoc
import io.github.matheotaku4.overlayrics.lyrics.SourceCredit
import io.github.matheotaku4.overlayrics.lyrics.SyncLevel
import io.github.matheotaku4.overlayrics.overlay.OverlayGeometry
import io.github.matheotaku4.overlayrics.overlay.OverlayMetrics
import io.github.matheotaku4.overlayrics.overlay.Pulse
import io.github.matheotaku4.overlayrics.overlay.ScrollController
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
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
        assertEquals(7.5f, scroll.valueAt(225L), 0.0001f)
        scroll.animateTo(2f, nowMs = 225L)
        assertEquals(7.5f, scroll.valueAt(225L), 0.0001f)
        assertEquals(3.375f, scroll.valueAt(450L), 0.0001f)
        scroll.animateTo(2f, nowMs = 300L)
        assertEquals(2f, scroll.valueAt(675L), 0.0001f)
        assertFalse(scroll.isAnimating(675L))
    }

    @Test
    fun pulseStaysInRangeAndRespectsReducedMotion() {
        assertEquals(0.725f, Pulse.alpha(0L, reduceMotion = false), 0.001f)
        assertEquals(1f, Pulse.alpha((Pulse.PERIOD_MS / 4.0).toLong(), reduceMotion = false), 0.001f)
        assertEquals(0.45f, Pulse.alpha((Pulse.PERIOD_MS * 3.0 / 4.0).toLong(), reduceMotion = false), 0.001f)
        assertEquals(0.85f, Pulse.alpha(123L, reduceMotion = true), 0.0001f)
        assertEquals(0.725f, Pulse.alpha(-500L, reduceMotion = false), 0.001f)
    }

    @Test
    fun geometryResolvesPositions() {
        val scroll = OverlaySettings(style = OverlayStyle.SCROLL)
        // Écran 1080×2400, fenêtre 760×440 : échelle 1, marges 36 / 72 en px logiques.
        assertEquals(36 to 72, OverlayGeometry.resolve(scroll.copy(position = OverlayPosition.TOP_LEFT), 1080, 2400, 760, 440))
        assertEquals(160 to 72, OverlayGeometry.resolve(scroll.copy(position = OverlayPosition.TOP_CENTER), 1080, 2400, 760, 440))
        assertEquals(284 to 72, OverlayGeometry.resolve(scroll.copy(position = OverlayPosition.TOP_RIGHT), 1080, 2400, 760, 440))
        assertEquals(160 to 980, OverlayGeometry.resolve(scroll.copy(position = OverlayPosition.CENTER), 1080, 2400, 760, 440))
        assertEquals(36 to 1888, OverlayGeometry.resolve(scroll.copy(position = OverlayPosition.BOTTOM_LEFT), 1080, 2400, 760, 440))
        assertEquals(160 to 1888, OverlayGeometry.resolve(scroll.copy(position = OverlayPosition.BOTTOM_CENTER), 1080, 2400, 760, 440))
        assertEquals(284 to 1888, OverlayGeometry.resolve(scroll.copy(position = OverlayPosition.BOTTOM_RIGHT), 1080, 2400, 760, 440))
        // Personnalisée : fractions de l'espace libre entre les marges.
        val custom = scroll.copy(position = OverlayPosition.CUSTOM, customXFraction = 0.25f, customYFraction = 0.75f)
        val (x, y) = OverlayGeometry.resolve(custom, 1080, 2400, 760, 440)
        assertEquals(98, x)
        assertEquals(1434, y)
        val (fx, fy) = OverlayGeometry.fractionsFrom(scroll, 1080, 2400, 760, 440, x, y)
        assertEquals(0.25f, fx, 0.002f)
        assertEquals(0.75f, fy, 0.002f)
    }

    @Test
    fun geometryKeepsScaledMarginsOnPhone() {
        // Téléphone 1080×2400, fenêtre Karaoké 1010 px de large : échelle 1010/920.
        val karaoke = OverlaySettings(style = OverlayStyle.KARAOKE, position = OverlayPosition.TOP_LEFT)
        val (x, y) = OverlayGeometry.resolve(karaoke, 1080, 2400, 1010, 220)
        val s = 1010f / 920f
        assertEquals((36f * s).toInt(), x)
        assertEquals((72f * s).toInt(), y)
        // Fenêtre plus grande que l'écran : ramenée en haut à gauche, jamais négative.
        val (x2, y2) = OverlayGeometry.resolve(karaoke.copy(position = OverlayPosition.BOTTOM_RIGHT), 300, 150, 400, 200)
        assertEquals(0, x2)
        assertEquals(0, y2)
    }

    @Test
    fun settingsDefaultsMatchDesktop() {
        val defaults = OverlaySettings()
        assertEquals(OverlayStyle.KARAOKE, defaults.style)
        assertEquals(OverlayPosition.BOTTOM_CENTER, defaults.position)
        assertEquals(44f, defaults.fontSizePx, 0.0001f)
        assertEquals(1.25f, defaults.lineHeight, 0.0001f)
        assertEquals(0.97f, defaults.opacity, 0.0001f)
        assertTrue(defaults.background)
        assertEquals(0.42f, defaults.backgroundOpacity, 0.0001f)
        assertEquals(22f, defaults.radius, 0.0001f)
        assertTrue(defaults.outline)
        assertEquals(1.5f, defaults.outlineWidth, 0.0001f)
        assertEquals(36, defaults.marginX)
        assertEquals(72, defaults.marginY)
        assertTrue(defaults.showCover)
        assertTrue(defaults.showCredit)
        assertTrue(defaults.showInstrumental)
        assertTrue(defaults.showTrackInfo)
        assertEquals(6000, defaults.instrumentalGapMs)
        assertTrue(defaults.autoOffset)
        assertEquals(60, defaults.fpsLimit)
        assertTrue(defaults.autoOffset)
    }

    @Test
    fun settingsClampOutOfRangeValues() {
        val clamped = OverlaySettings(
            fontSizePx = 500f,
            lineHeight = 9f,
            opacity = 5f,
            backgroundOpacity = 4f,
            radius = 999f,
            outlineWidth = 50f,
            instrumentalGapMs = 999_999,
            offsetMs = 99_999,
            fpsLimit = 999,
            marginX = -10,
            customXFraction = 3f,
            widthDp = 5_000f,
            preferredPlayer = "  spotify  ",
        ).clamped()
        assertEquals(OverlaySettings.MAX_FONT_PX, clamped.fontSizePx, 0.0001f)
        assertEquals(OverlaySettings.MAX_LINE_HEIGHT, clamped.lineHeight, 0.0001f)
        assertEquals(1f, clamped.opacity, 0.0001f)
        assertEquals(1f, clamped.backgroundOpacity, 0.0001f)
        assertEquals(OverlaySettings.MAX_RADIUS, clamped.radius, 0.0001f)
        assertEquals(OverlaySettings.MAX_OUTLINE, clamped.outlineWidth, 0.0001f)
        assertEquals(OverlaySettings.MAX_GAP_MS, clamped.instrumentalGapMs)
        assertEquals(OverlaySettings.MAX_OFFSET_MS, clamped.offsetMs)
        assertEquals(OverlaySettings.MAX_FPS, clamped.fpsLimit)
        assertEquals(OverlaySettings.MIN_MARGIN, clamped.marginX)
        assertEquals(1f, clamped.customXFraction, 0.0001f)
        assertEquals(OverlaySettings.MAX_WIDTH_DP, clamped.widthDp!!, 0.0001f)
        assertEquals("spotify", clamped.preferredPlayer)

        val low = OverlaySettings(
            fontSizePx = -3f,
            lineHeight = 0f,
            opacity = 0.001f,
            backgroundOpacity = -1f,
            outlineWidth = -2f,
            instrumentalGapMs = 10,
            offsetMs = -99_999,
            fpsLimit = 1,
            customYFraction = -1f,
            heightDp = 1f,
            marginY = 9999,
        ).clamped()
        assertEquals(OverlaySettings.MIN_FONT_PX, low.fontSizePx, 0.0001f)
        assertEquals(OverlaySettings.MIN_LINE_HEIGHT, low.lineHeight, 0.0001f)
        assertEquals(OverlaySettings.MIN_OPACITY, low.opacity, 0.0001f)
        assertEquals(0f, low.backgroundOpacity, 0.0001f)
        assertEquals(0f, low.outlineWidth, 0.0001f)
        assertEquals(OverlaySettings.MIN_GAP_MS, low.instrumentalGapMs)
        assertEquals(OverlaySettings.MIN_OFFSET_MS, low.offsetMs)
        assertEquals(OverlaySettings.MIN_FPS, low.fpsLimit)
        assertEquals(0f, low.customYFraction, 0.0001f)
        assertEquals(OverlaySettings.MIN_HEIGHT_DP, low.heightDp!!, 0.0001f)
        assertEquals(OverlaySettings.MAX_MARGIN, low.marginY)

        val nan = OverlaySettings(fontSizePx = Float.NaN, opacity = Float.NaN, lineHeight = Float.NaN).clamped()
        assertEquals(44f, nan.fontSizePx, 0.0001f)
        assertEquals(0.97f, nan.opacity, 0.0001f)
        assertEquals(1.25f, nan.lineHeight, 0.0001f)
    }

    @Test
    fun enumIdsFallBackToDefaults() {
        assertEquals(OverlayStyle.SCROLL, OverlayStyle.fromId("scroll"))
        assertEquals(OverlayStyle.PANEL, OverlayStyle.fromId("panel"))
        assertEquals(OverlayStyle.KARAOKE, OverlayStyle.fromId("unknown"))
        assertEquals(OverlayStyle.KARAOKE, OverlayStyle.fromId(null))
        assertEquals(OverlayPosition.TOP_LEFT, OverlayPosition.fromId("top_left"))
        assertEquals(OverlayPosition.CENTER_RIGHT, OverlayPosition.fromId("center_right"))
        assertEquals(OverlayPosition.BOTTOM_CENTER, OverlayPosition.fromId("unknown"))
        assertEquals(OverlayPosition.BOTTOM_CENTER, OverlayPosition.fromId(null))
        assertEquals(920f, OverlayStyle.KARAOKE.defaultWidth(), 0.0001f)
        assertEquals(200f, OverlayStyle.KARAOKE.defaultHeight(), 0.0001f)
        assertEquals(760f, OverlayStyle.SCROLL.defaultWidth(), 0.0001f)
        assertEquals(440f, OverlayStyle.SCROLL.defaultHeight(), 0.0001f)
        assertEquals(660f, OverlayStyle.PANEL.defaultWidth(), 0.0001f)
        assertEquals(580f, OverlayStyle.PANEL.defaultHeight(), 0.0001f)
    }

    @Test
    fun presetsApplyDesktopValuesAndKeepPositionAndStyle() {
        assertEquals(8, Preset.entries.size)
        assertEquals(1, Preset.ofGroup(PresetGroup.DEFAULT).size)
        val base = OverlaySettings(style = OverlayStyle.PANEL, position = OverlayPosition.TOP_LEFT, fontSizePx = 30f, marginX = 10)

        val minimal = Preset.MINIMAL.apply(base)
        assertEquals(OverlayStyle.PANEL, minimal.style)
        assertEquals(OverlayPosition.TOP_LEFT, minimal.position)
        assertEquals(10, minimal.marginX)
        assertEquals(26f, minimal.fontSizePx, 0.0001f)
        assertEquals(1.15f, minimal.lineHeight, 0.0001f)
        assertEquals(1.0f, minimal.opacity, 0.0001f)
        assertFalse(minimal.background)
        assertEquals(0f, minimal.backgroundOpacity, 0.0001f)
        assertEquals(0f, minimal.radius, 0.0001f)
        assertTrue(minimal.outline)
        assertEquals(2.5f, minimal.outlineWidth, 0.0001f)
        assertFalse(minimal.showCover)
        assertFalse(minimal.showTrackInfo)
        assertTrue(minimal.showInstrumental)

        val large = Preset.SIZE_LARGE.apply(base)
        assertEquals(60f, large.fontSizePx, 0.0001f)
        assertEquals(1.25f, large.lineHeight, 0.0001f)
        val small = Preset.SIZE_SMALL.apply(base)
        assertEquals(30f, small.fontSizePx, 0.0001f)
        assertEquals(1.20f, small.lineHeight, 0.0001f)
        val none = Preset.OPACITY_NONE.apply(base)
        assertEquals(1.0f, none.opacity, 0.0001f)
        assertFalse(none.background)
        val light = Preset.OPACITY_LIGHT.apply(base)
        assertEquals(0.90f, light.opacity, 0.0001f)
        assertTrue(light.background)
        assertEquals(0.22f, light.backgroundOpacity, 0.0001f)

        val custom = base.copy(fontSizePx = 55f, background = false, radius = 5f, showCover = false)
        val bl = Preset.BETTER_LYRICS.apply(custom)
        assertEquals(44f, bl.fontSizePx, 0.0001f)
        assertEquals(0.97f, bl.opacity, 0.0001f)
        assertTrue(bl.background)
        assertEquals(0.42f, bl.backgroundOpacity, 0.0001f)
        assertEquals(22f, bl.radius, 0.0001f)
        assertTrue(bl.showCover)
        assertEquals(1.5f, bl.outlineWidth, 0.0001f)
    }

    @Test
    fun sourceSettingsToggleReorderAndLabels() {
        val defaults = SourceSettings()
        assertEquals(listOf("betterlyrics", "unison", "lrclib", "youlyplus", "lrcred"), defaults.enabled())
        assertTrue(defaults.isEnabled("lrclib"))
        assertEquals("lrc.red", SourceSettings.label("lrcred"))
        val off = defaults.setEnabled("unison", false)
        assertEquals(listOf("betterlyrics", "lrclib", "youlyplus", "lrcred"), off.enabled())
        val moved = off.move("lrcred", -1)
        assertEquals(listOf("betterlyrics", "lrclib", "lrcred", "youlyplus"), moved.enabled())
        assertEquals(listOf("lrcred", "betterlyrics", "lrclib", "youlyplus"), moved.move("lrcred", -99).enabled())
        assertEquals(listOf("betterlyrics", "lrclib", "youlyplus", "lrcred"), moved.move("lrcred", 99).enabled())
        assertFalse(moved.setEnabled("inconnu", true).enabled().contains("inconnu"))
        // Les doublons et identifiants inconnus sont nettoyés.
        val cleaned = SourceSettings(order = listOf("LRCLIB", "lrclib", "bogus", "unison"))
        assertEquals(listOf("lrclib", "unison"), cleaned.enabled())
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
    fun manualChoicesRoundTrip() {
        assertTrue(ManualChoices.decode(null).isEmpty())
        assertTrue(ManualChoices.decode("oops").isEmpty())
        var map = ManualChoices.withChoice(emptyMap(), "track-1", ManualChoice.MANUAL)
        map = ManualChoices.withChoice(map, "track-2", ManualChoice.NONE)
        val decoded = ManualChoices.decode(ManualChoices.encode(map))
        assertEquals(ManualChoice.MANUAL, decoded["track-1"])
        assertEquals(ManualChoice.NONE, decoded["track-2"])
        val cleared = ManualChoices.withChoice(map, "track-1", null)
        assertNull(cleared["track-1"])
        assertEquals(1, cleared.size)
        var big = emptyMap<String, ManualChoice>()
        for (i in 0 until ManualChoices.MAX_ENTRIES + 5) {
            big = ManualChoices.withChoice(big, "t-$i", ManualChoice.MANUAL)
        }
        assertEquals(ManualChoices.MAX_ENTRIES, big.size)
    }

    @Test
    fun offsetLearningMatchesDesktopRules() {
        assertFalse(OffsetLearning.compute(emptyList()).active)
        // Moins de 3 échantillons : pas d'apprentissage.
        assertEquals(false, OffsetLearning.compute(listOf(50, 50)).active)
        val three = OffsetLearning.compute(listOf(50, 60, 40))
        assertTrue(three.active)
        assertEquals(50, three.valueMs)
        // Médiane sous 10 ms : zéro.
        val zero = OffsetLearning.compute(listOf(4, 6, 8))
        assertTrue(zero.active)
        assertEquals(0, zero.valueMs)
        // Écart de 150 ms accepté, 160 ms rejeté.
        assertTrue(OffsetLearning.compute(listOf(50, 60, -100)).active)
        assertFalse(OffsetLearning.compute(listOf(50, 60, -110)).active)
        // Plafond ±500 ms.
        val capped = OffsetLearning.compute(listOf(900, 950, 1000))
        assertEquals(OffsetLearning.MAX_MS, capped.valueMs)

        var map = emptyMap<String, Map<String, Int>>()
        map = OffsetLearning.record(map, "spotify", "t1", 50)
        map = OffsetLearning.record(map, "spotify", "t2", 60)
        assertNull(OffsetLearning.learnedValue(map, "spotify"))
        map = OffsetLearning.record(map, "spotify", "t3", 40)
        assertEquals(50, OffsetLearning.learnedValue(map, "spotify"))
        assertEquals(3, OffsetLearning.trackCount(map, "spotify"))
        // Même morceau : remplace l'échantillon.
        map = OffsetLearning.record(map, "spotify", "t3", 55)
        assertEquals(3, OffsetLearning.trackCount(map, "spotify"))
        for (i in 4..8) map = OffsetLearning.record(map, "spotify", "t$i", 50)
        assertEquals(OffsetLearning.MAX_TRACKS, OffsetLearning.trackCount(map, "spotify"))
        assertFalse(map["spotify"]!!.containsKey("t1"))

        val removed = OffsetLearning.removeTrack(map, "spotify", "t8")
        assertFalse(removed["spotify"]!!.containsKey("t8"))
        assertEquals(map, OffsetLearning.decode(OffsetLearning.encode(map)))
        assertEquals("spotify", OffsetLearning.decode(OffsetLearning.encode(map)).keys.first())
    }

    @Test
    fun lyricsCacheRoundTripWithCreditAndParts() {
        val doc = LyricsDoc(
            sync = SyncLevel.SYLLABLE,
            format = io.github.matheotaku4.overlayrics.lyrics.LyricsFormat.TTML,
            lines = listOf(
                LyricLine(
                    startMs = 1_000L,
                    endMs = 3_000L,
                    text = "Hello world",
                    words = listOf(
                        LyricWord(
                            "Hello",
                            1_000L,
                            1_800L,
                            parts = listOf(
                                LyricPart("Hel", 1_000L, 1_400L, true),
                                LyricPart("lo", 1_400L, 1_800L, true),
                            ),
                        ),
                        LyricWord("world", 1_800L, 3_000L),
                    ),
                    background = listOf(LyricWord("(echo)", 2_000L, 2_800L)),
                    agent = "v1",
                    singer = "Chanteur",
                ),
            ),
            sourceId = "lrcred",
            sourceLabel = "lrc.red",
            credit = SourceCredit("Unison", "https://unison.betterlyrics.org", "boidu", "https://unison.betterlyrics.org/curator/x"),
            title = "Titre « spécial » \uD83C\uDFB5",
            artist = "Artiste",
            album = "Album",
            durationMs = 181_000L,
            language = "fr",
            rtl = false,
            duet = true,
            primaryAgent = "v1",
        )
        val decoded = LyricsCache.decode(LyricsCache.encode(doc))
        assertEquals(doc, decoded)
        assertEquals("Lyrics from Unison · submitted by boidu", decoded!!.creditText(false))
        assertEquals(2, decoded.lines[0].words[0].parts.size)
    }

    @Test
    fun lyricsCacheReadsLegacyCreditText() {
        val legacy = """{"sync":"LINE","source_id":"lrcred","source_label":"lrc.red","credit":"Lyrics from lrc.red",""" +
            """"lines":[{"start_ms":0,"end_ms":2000,"text":"Salut","words":[]}]}"""
        val doc = LyricsCache.decode(legacy)
        assertNotNull(doc)
        assertEquals("lrc.red", doc!!.credit?.service)
        assertEquals("Lyrics from lrc.red", doc.creditText(false))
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
    fun lyricsDocDerivedFieldsAndCredit() {
        val doc = LyricsDoc(
            sync = SyncLevel.WORD,
            lines = listOf(
                LyricLine(
                    0L, 1_000L, "",
                    words = listOf(
                        LyricWord("", 0L, 0L, parts = listOf(LyricPart("Bon", 0L, 400L), LyricPart("jour", 400L, 900L, true))),
                        LyricWord("toi", 900L, 1_000L),
                    ),
                    agent = "v1",
                ),
                LyricLine(2_000L, 3_000L, "Salut", words = listOf(LyricWord("Salut", 2_000L, 3_000L)), agent = "v2"),
                LyricLine(4_000L, 5_000L, "Tous", words = listOf(LyricWord("Tous", 4_000L, 5_000L)), agent = "v1000"),
            ),
            sourceLabel = "LRCLIB",
        ).refreshed()
        assertEquals("Bonjour toi", doc.lines[0].text)
        assertEquals(900L, doc.lines[0].words[0].endMs)
        assertEquals(900L, doc.lines[0].words[1].startMs)
        assertTrue(doc.duet)
        assertEquals("v1", doc.primaryAgent)
        assertTrue(doc.isSecondarySinger(doc.lines[1]))
        assertFalse(doc.isSecondarySinger(doc.lines[0]))
        assertFalse(doc.isSecondarySinger(doc.lines[2]))
        assertEquals("Paroles : LRCLIB", doc.creditText(true))
        assertNull(doc.creditText(false))
        val withCredit = doc.copy(credit = SourceCredit("lrc.red", "https://lrc.red/s/X"))
        assertEquals("Lyrics from lrc.red", withCredit.creditText(true))
        assertEquals(2, withCredit.preview(2).lines().size)
        assertEquals("Bonjour toi\nSalut", withCredit.preview(2))
    }

    @Test
    fun lyricsDocInstrumentalGaps() {
        val doc = LyricsDoc(
            sync = SyncLevel.LINE,
            lines = listOf(
                LyricLine(9_000L, 12_000L, "a"),
                LyricLine(20_000L, 23_000L, "b"),
            ),
        )
        val gaps = doc.instrumentalGaps(6_000L, 32_000L)
        assertEquals(listOf(0L to 9_000L, 12_000L to 20_000L, 23_000L to 32_000L), gaps)
        // Seuil à 8 500 ms : l'interlude de 8 000 ms est ignoré, l'intro et l'outro de 9 000 ms restent.
        assertEquals(listOf(0L to 9_000L, 23_000L to 32_000L), doc.instrumentalGaps(8_500L, 32_000L))
        assertEquals(listOf(0L to 9_000L, 12_000L to 20_000L), doc.instrumentalGaps(6_000L, null))
        assertEquals(emptyList<Pair<Long, Long>>(), doc.copy(sync = SyncLevel.PLAIN).instrumentalGaps(6_000L, 32_000L))
        assertEquals(emptyList<Pair<Long, Long>>(), doc.copy(instrumentalOnly = true, lines = emptyList()).instrumentalGaps(6_000L, 32_000L))
    }

    @Test
    fun overlayMetricsFollowStyleProportions() {
        val karaoke = OverlaySettings(style = OverlayStyle.KARAOKE)
        val scroll = OverlaySettings(style = OverlayStyle.SCROLL)
        val panel = OverlaySettings(style = OverlayStyle.PANEL)
        // Téléphone 1080×2400, densité 3 : largeur auto = min(1080−72, 1920) = 1008 px.
        assertEquals(1008, OverlayMetrics.widthPx(karaoke, 1080, 3f))
        assertEquals(1920, OverlayMetrics.widthPx(karaoke, 2400, 3f))
        val w = 1008
        assertEquals(Math.round(w * 200f / 920f), OverlayMetrics.heightPx(karaoke, w, 3f))
        assertEquals(Math.round(w * 440f / 760f), OverlayMetrics.heightPx(scroll, w, 3f))
        assertEquals(Math.round(w * 580f / 660f), OverlayMetrics.heightPx(panel, w, 3f))
        // Taille personnalisée (mode édition) en dp.
        val custom = scroll.copy(widthDp = 300f, heightDp = 140f)
        assertEquals(600, OverlayMetrics.widthPx(custom, 1080, 2f))
        assertEquals(280, OverlayMetrics.heightPx(custom, 600, 2f))
        // Aperçu : mêmes proportions.
        assertEquals(760f * 440f / 760f, OverlayMetrics.previewHeightDp(scroll, 760f), 0.001f)
        assertEquals(320f * 580f / 660f, OverlayMetrics.previewHeightDp(panel, 320f), 0.001f)
        assertEquals(140f, OverlayMetrics.previewHeightDp(custom, 320f), 0.001f)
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
