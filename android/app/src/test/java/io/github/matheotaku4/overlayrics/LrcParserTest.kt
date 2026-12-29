package io.github.matheotaku4.overlayrics

import io.github.matheotaku4.overlayrics.lyrics.LrcParser
import io.github.matheotaku4.overlayrics.lyrics.SyncLevel
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class LrcParserTest {
    private val lrc = """
        [ti:Test Song]
        [ar:Test Artist]
        [al:Test Album]
        [00:01.00]First line
        [00:05.50][01:10.25]Chorus line
        [00:09.75]Third line
    """.trimIndent()

    @Test
    fun parsesLineSyncedLrc() {
        val doc = LrcParser.parse(lrc)
        assertNotNull(doc)
        doc!!
        assertEquals(SyncLevel.LINE, doc.sync)
        assertEquals("Test Song", doc.title)
        assertEquals("Test Artist", doc.artist)
        assertEquals("Test Album", doc.album)
        assertEquals(4, doc.lines.size)
        assertEquals(1_000L, doc.lines[0].startMs)
        assertEquals(5_500L, doc.lines[0].endMs)
        assertEquals("First line", doc.lines[0].text)
        assertEquals(5_500L, doc.lines[1].startMs)
        assertEquals("Chorus line", doc.lines[1].text)
        assertEquals(9_750L, doc.lines[2].startMs)
        assertEquals("Third line", doc.lines[2].text)
        assertEquals(70_250L, doc.lines[3].startMs)
        assertEquals(74_250L, doc.lines[3].endMs)
        // Ligne seule : un seul mot daté qui couvre la ligne entière.
        assertEquals(1, doc.lines[0].words.size)
        assertEquals("First line", doc.lines[0].words[0].text)
        assertEquals(1_000L, doc.lines[0].words[0].startMs)
        assertEquals(5_500L, doc.lines[0].words[0].endMs)
    }

    @Test
    fun parsesEnhancedLrcWordTimings() {
        val enhanced = "[00:10.00]<00:10.00>Hello <00:10.50>world <00:11.20>again\n[00:13.00]Next line\n"
        val doc = LrcParser.parse(enhanced)!!
        assertEquals(SyncLevel.WORD, doc.sync)
        val first = doc.lines[0]
        assertEquals("Hello world again", first.text)
        assertEquals(3, first.words.size)
        assertEquals(10_500L, first.words[1].startMs)
        assertEquals(11_200L, first.words[1].endMs)
        assertEquals(13_000L, first.words[2].endMs)
        assertEquals(13_000L, first.endMs)
        // La seconde ligne n'a pas d'horodatage de mot : un seul mot, ligne entière.
        assertEquals(1, doc.lines[1].words.size)
        assertEquals("Next line", doc.lines[1].words[0].text)
        assertEquals(SyncLevel.WORD, doc.sync)
    }

    @Test
    fun parsesLrcredStyleEnhancedLineWithTrailingTag() {
        val text = "[00:02.27]<00:02.27>She <00:02.56>keeps <00:02.95>Moët <00:03.41>et <00:03.80>Chandon <00:05.04>\n" +
            "[00:05.18]<00:05.18>In <00:05.45>her <00:05.80>pretty <00:06.21>cabinet <00:07.16>\n"
        val doc = LrcParser.parse(text)!!
        assertEquals(SyncLevel.WORD, doc.sync)
        val line = doc.lines[0]
        assertEquals("She keeps Moët et Chandon", line.text)
        assertEquals(5, line.words.size)
        assertEquals(3_800L, line.words[4].startMs)
        assertEquals(5_180L, line.words[4].endMs)
        assertEquals(5_180L, line.endMs)
        assertTrue(LrcParser.looksLikeLrc(text))
    }

    @Test
    fun appliesPositiveAndNegativeOffsets() {
        val positive = LrcParser.parse("[offset:500]\n[00:01.00]Shifted\n")!!
        assertEquals(1_500L, positive.lines[0].startMs)
        val negative = LrcParser.parse("[offset:-500]\n[00:01.00]Shifted\n")!!
        assertEquals(500L, negative.lines[0].startMs)
        val floored = LrcParser.parse("[offset:-5000]\n[00:01.00]Shifted\n")!!
        assertEquals(0L, floored.lines[0].startMs)
    }

    @Test
    fun boundsLineEndAfterLongGap() {
        val doc = LrcParser.parse("[00:01.00]Short\n[00:20.00]After silence\n")!!
        assertEquals(1_000L, doc.lines[0].startMs)
        assertEquals(5_000L, doc.lines[0].endMs) // 1 000 + 4 000, écart trop grand
    }

    @Test
    fun capsLineEndAtSixSeconds() {
        // Écart de 5 s : la ligne dure jusqu'à la suivante ; au-delà de 6 s, 4 s.
        val close = LrcParser.parse("[00:01.00]A\n[00:06.00]B\n")!!
        assertEquals(6_000L, close.lines[0].endMs)
        val far = LrcParser.parse("[00:01.00]A\n[00:07.01]B\n")!!
        assertEquals(5_000L, far.lines[0].endMs)
    }

    @Test
    fun fallsBackToPlainTextWhenUntimed() {
        val doc = LrcParser.parse("[ti:Poem]\n[ar:Someone]\nFirst verse\nSecond verse\n\nThird verse\n")!!
        assertEquals(SyncLevel.PLAIN, doc.sync)
        assertEquals("Poem", doc.title)
        assertEquals("Someone", doc.artist)
        assertEquals(3, doc.lines.size)
        assertEquals("First verse", doc.lines[0].text)
        assertEquals(0L, doc.lines[0].startMs)
        assertEquals(4_000L, doc.lines[1].startMs)
        assertEquals(8_000L, doc.lines[2].startMs)
        assertEquals(16_000L, doc.lines[2].endMs)
    }

    @Test
    fun plainParserSkipsBlankLinesAndKeepsOrder() {
        val doc = LrcParser.parsePlain("\uFEFFOne\n\n  Two  \nThree\n")
        assertEquals(SyncLevel.PLAIN, doc.sync)
        assertEquals(listOf("One", "Two", "Three"), doc.lines.map { it.text })
    }

    @Test
    fun emptyOrBlankContentGivesNull() {
        assertNull(LrcParser.parse(""))
        assertNull(LrcParser.parse("   \n\n"))
        assertNull(LrcParser.parse("[ti:Only metadata]\n"))
    }

    @Test
    fun handlesBomAndCrlf() {
        val doc = LrcParser.parse("\uFEFF[00:01.00]Line one\r\n[00:03.00]Line two\r\n")!!
        assertEquals(2, doc.lines.size)
        assertEquals("Line one", doc.lines[0].text)
        assertEquals("Line two", doc.lines[1].text)
    }

    @Test
    fun acceptsTimestampVariants() {
        assertEquals(61_000L, LrcParser.parseTimestamp("01:01"))
        assertEquals(65_500L, LrcParser.parseTimestamp("01:05.5"))
        assertEquals(65_050L, LrcParser.parseTimestamp("01:05.05"))
        assertEquals(65_005L, LrcParser.parseTimestamp("01:05.005"))
        assertEquals(65_500L, LrcParser.parseTimestamp("01:05:5"))
        assertEquals(65_500L, LrcParser.parseTimestamp("01:05,50"))
        assertNull(LrcParser.parseTimestamp("01:60.00"))
        assertNull(LrcParser.parseTimestamp("not a time"))
        assertNull(LrcParser.parseTimestamp("01"))
        assertNull(LrcParser.parseTimestamp(""))
    }

    @Test
    fun notLrcWhenNoTimestampTag() {
        assertFalse(LrcParser.looksLikeLrc("Hello world\nAnother line\n"))
        assertFalse(LrcParser.looksLikeLrc("[ti:Song]\n"))
    }

    @Test
    fun multipleTimestampsOnOneLineProduceSeparateLines() {
        val doc = LrcParser.parse("[00:05.00][00:15.00][00:25.00]Chorus\n[00:10.00]Verse\n")!!
        assertEquals(4, doc.lines.size)
        assertEquals("Chorus", doc.lines[0].text)
        assertEquals("Verse", doc.lines[1].text)
        assertEquals("Chorus", doc.lines[2].text)
        assertEquals("Chorus", doc.lines[3].text)
        assertEquals(25_000L, doc.lines[3].startMs)
    }

    @Test
    fun wordTimingNeverStartsBeforeLineOrEndsAfterIt() {
        // Horodatage de mot antérieur au début de ligne : ramené au début.
        val doc = LrcParser.parse("[00:10.00]<00:09.00>Early <00:12.00>Late\n[00:15.00]Next\n")!!
        val line = doc.lines[0]
        assertEquals(10_000L, line.words[0].startMs)
        assertEquals(12_000L, line.words[0].endMs)
        assertEquals(15_000L, line.words[1].endMs)
    }

    @Test
    fun bodyWithLiteralAngleBracketsIsPlain() {
        val doc = LrcParser.parse("[00:01.00]a < b and c > d\n")!!
        assertEquals(SyncLevel.LINE, doc.sync)
        assertEquals("a < b and c > d", doc.lines[0].text)
    }
}
