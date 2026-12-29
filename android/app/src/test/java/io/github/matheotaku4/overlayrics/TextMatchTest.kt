package io.github.matheotaku4.overlayrics

import io.github.matheotaku4.overlayrics.lyrics.DurationFit
import io.github.matheotaku4.overlayrics.lyrics.TextMatch
import io.github.matheotaku4.overlayrics.media.TrackInfo
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class TextMatchTest {
    @Test
    fun cleansNoisyTitles() {
        assertEquals("Killer Queen", TextMatch.cleanTitle("Killer Queen (Remastered 2011)"))
        assertEquals("Bohemian Rhapsody", TextMatch.cleanTitle("Bohemian Rhapsody (Official Video)"))
        assertEquals("Some Song", TextMatch.cleanTitle("Some Song [Official Lyric Video]"))
        assertEquals("Song", TextMatch.cleanTitle("Song (feat. Guest)"))
        // Un « feat. » hors parenthèses n'est retiré que dans la seconde moitié
        // du titre (même règle que le bureau, pour ne pas casser « With … »).
        assertEquals("A Very Long Song Title", TextMatch.cleanTitle("A Very Long Song Title feat. Guest"))
        assertEquals("A Very Long Song Title", TextMatch.cleanTitle("A Very Long Song Title ft. Guest"))
        assertEquals("Song feat. Guest", TextMatch.cleanTitle("Song feat. Guest"))
        assertEquals("Song", TextMatch.cleanTitle("Song - Official Video"))
        assertEquals("Song", TextMatch.cleanTitle("Song - Topic"))
        assertEquals("Song", TextMatch.cleanTitle("Song - Remastered 2011"))
        assertEquals("Song", TextMatch.cleanTitle("Song VEVO"))
        // Un qualificatif utile est conservé : une version live a d'autres paroles.
        assertEquals("Song (Live)", TextMatch.cleanTitle("Song (Live)"))
        assertEquals("Song (Acoustic)", TextMatch.cleanTitle("Song (Acoustic)"))
        assertEquals("Song", TextMatch.cleanTitle("  Song  "))
    }

    @Test
    fun cleansArtists() {
        assertEquals("Artist", TextMatch.cleanArtist("Artist - Topic"))
        assertEquals("Artist", TextMatch.cleanArtist("Artist - topic"))
        assertEquals("Artist", TextMatch.cleanArtist("Artist VEVO"))
        assertEquals("Artist", TextMatch.cleanArtist("Artist - VEVO"))
        assertEquals("The Band", TextMatch.cleanArtist("  The   Band "))
    }

    @Test
    fun normalizesForComparison() {
        assertEquals("beyonce deja vu", TextMatch.normalize("Beyoncé — Déjà Vu!"))
        assertEquals("force honneur", TextMatch.normalize("Force & Honneur"))
        // Les écritures non latines sont conservées.
        assertEquals("東京", TextMatch.normalize("東京"))
        assertEquals("", TextMatch.normalize("!!! ---"))
    }

    @Test
    fun computesTextSimilarity() {
        assertEquals(1f, TextMatch.textSimilarity("Killer Queen", "Killer Queen"), 0.0001f)
        assertEquals(0.95f, TextMatch.textSimilarity("Killer Queen", "Killer Queen Live"), 0.0001f)
        // Le nettoyage des parenthèses est fait par cleanTitle, pas par textSimilarity.
        assertEquals(1f, TextMatch.textSimilarity(TextMatch.cleanTitle("Killer Queen (Remastered 2011)"), TextMatch.cleanTitle("Killer Queen")), 0.0001f)
        assertEquals(1f, TextMatch.textSimilarity("Déjà Vu", "deja vu"), 0.0001f)
        assertTrue(TextMatch.textSimilarity("Killer Queen", "Bohemian Rhapsody") < 0.2f)
        assertEquals(0f, TextMatch.textSimilarity("", "anything"), 0.0001f)
    }

    @Test
    fun matchesArtistListsAndFeaturedArtists() {
        assertEquals(1f, TextMatch.artistSimilarity("Justice", "Justice, Connan Mockasin"), 0.0001f)
        assertEquals(1f, TextMatch.artistSimilarity("Daft Punk", "Daft Punk, Pharrell Williams"), 0.0001f)
        assertTrue(TextMatch.artistSimilarity("Queen", "Some Other Artist") < 0.34f)
    }

    @Test
    fun scoresCandidatesLikeDesktop() {
        val queen = TrackInfo("Killer Queen (Remastered 2011)", "Queen", "Sheer Heart Attack", 181_000L)
        val good = TextMatch.matchScore(queen, "Killer Queen", "Queen", 181_000L)
        assertTrue(good.valid)
        assertTrue(good.total > 0.95f)

        val wrongArtist = TextMatch.matchScore(queen, "Killer Queen", "A Tribute Band", 181_000L)
        assertFalse(wrongArtist.valid)

        val wrongDuration = TextMatch.matchScore(queen, "Killer Queen", "Queen", 205_000L)
        assertFalse(wrongDuration.valid)

        val unknownDuration = TextMatch.matchScore(queen, "Killer Queen", "Queen", null)
        assertTrue(unknownDuration.valid)
        assertEquals(0.6f, unknownDuration.duration, 0.0001f)

        val unrelated = TextMatch.matchScore(queen, "Another One Bites the Dust", "Queen", 181_000L)
        assertFalse(unrelated.valid)
    }

    @Test
    fun durationFitThresholds() {
        assertEquals(DurationFit.CLOSE, TextMatch.durationFit(181_000L, 183_000L))
        assertEquals(DurationFit.ACCEPTABLE, TextMatch.durationFit(181_000L, 185_000L))
        assertEquals(DurationFit.LOOSE, TextMatch.durationFit(181_000L, 190_000L))
        assertEquals(DurationFit.BAD, TextMatch.durationFit(181_000L, 192_000L))
        assertEquals(DurationFit.UNKNOWN, TextMatch.durationFit(null, 181_000L))
        assertEquals(DurationFit.UNKNOWN, TextMatch.durationFit(181_000L, 0L))
    }

    @Test
    fun trackKeyIsStableUniqueAndFileSafe() {
        val plain = TrackInfo("Killer Queen", "Queen", "Sheer Heart Attack", 181_000L)
        val noisy = TrackInfo("Killer Queen (Remastered 2011)", "Queen - Topic", "Sheer Heart Attack", 181_200L)
        val key = TextMatch.trackKey(plain)
        assertEquals(key, TextMatch.trackKey(plain))
        assertEquals(key, TextMatch.trackKey(noisy))
        assertTrue(Regex("[a-z0-9-]+").matches(key))
        assertTrue(key.startsWith("killerqueen-queen-"))
        assertEquals(16, key.substringAfterLast('-').length)
        assertNotEquals(key, TextMatch.trackKey(TrackInfo("Bohemian Rhapsody", "Queen", "A Night at the Opera", 355_000L)))
        assertNotEquals(key, TextMatch.trackKey(TrackInfo("Killer Queen", "Queen", "Sheer Heart Attack", 200_000L)))
        // Titre sans caractère ASCII : repli sur « track ».
        val cjk = TextMatch.trackKey(TrackInfo("東京", "歌手", "", 100_000L))
        assertTrue(cjk.startsWith("track-"))
    }

    @Test
    fun offsetKeyIgnoresNoiseAndDuration() {
        val a = TextMatch.offsetKey(TrackInfo("Killer Queen (Remastered 2011)", "Queen - Topic", "X", 181_000L))
        val b = TextMatch.offsetKey(TrackInfo("Killer Queen", "Queen", "Y", 182_000L))
        assertEquals("killer queen|queen", a)
        assertEquals(a, b)
    }

    @Test
    fun fnv1a64MatchesKnownVectors() {
        assertEquals(java.lang.Long.parseUnsignedLong("cbf29ce484222325", 16), TextMatch.fnv1a64(""))
        assertEquals(java.lang.Long.parseUnsignedLong("af63dc4c8601ec8c", 16), TextMatch.fnv1a64("a"))
    }
}
