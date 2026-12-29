package io.github.matheotaku4.overlayrics

import io.github.matheotaku4.overlayrics.lyrics.LyricsFormat
import io.github.matheotaku4.overlayrics.lyrics.SyncLevel
import io.github.matheotaku4.overlayrics.lyrics.TtmlParser
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class TtmlParserTest {
    private val sample = """<?xml version="1.0" encoding="UTF-8"?>
<tt xmlns="http://www.w3.org/ns/ttml" xmlns:ttm="http://www.w3.org/ns/ttml#metadata" xmlns:itunes="http://music.apple.com/lyric-ttml-internal" itunes:timing="Word" xml:lang="en">
  <head><metadata>
    <ttm:agent type="person" xml:id="v1"><ttm:name type="full">Singer One</ttm:name></ttm:agent>
    <ttm:agent type="person" xml:id="v2"><ttm:name type="full">Singer Two</ttm:name></ttm:agent>
  </metadata></head>
  <body><div>
    <p begin="00:00:01.000" end="00:00:04.500" ttm:agent="v1" itunes:key="L1"><span begin="00:00:01.000" end="00:00:01.600">Ne</span><span begin="00:00:01.600" end="00:00:02.000">ver </span><span begin="00:00:02.000" end="00:00:02.700">gon</span><span begin="00:00:02.700" end="00:00:03.200">na </span><span begin="00:00:03.200" end="00:00:04.500">give</span><span ttm:role="x-bg"> <span begin="00:00:03.600" end="00:00:04.400">(ooh)</span></span></p>
    <p begin="0:05.000" end="0:07.000" ttm:agent="v2"><span begin="0:05.000" end="0:06.000">Hello </span><span begin="0:06.000" end="0:07.000">world</span></p>
    <p begin="00:00:08.000" end="00:00:10.000" ttm:agent="v1"><span begin="00:00:08.000" end="00:00:10.000">Whole line span</span></p>
  </div></body>
</tt>"""

    @Test
    fun parsesSyllablesBackgroundAndAgents() {
        val doc = TtmlParser.parse(sample)
        assertNotNull(doc)
        doc!!
        assertEquals(LyricsFormat.TTML, doc.format)
        assertEquals(SyncLevel.SYLLABLE, doc.sync)
        assertEquals(3, doc.lines.size)
        assertFalse(doc.rtl)
        assertEquals("en", doc.language)
        assertTrue(doc.duet)
        assertEquals("v1", doc.primaryAgent)

        val l0 = doc.lines[0]
        assertEquals(1_000L, l0.startMs)
        assertEquals(4_500L, l0.endMs)
        assertEquals("v1", l0.agent)
        assertEquals("Singer One", l0.singer)
        assertEquals("Never gonna give", l0.text)
        assertEquals(3, l0.words.size)
        assertEquals("Never", l0.words[0].text)
        assertEquals(2, l0.words[0].parts.size)
        assertEquals(1_000L, l0.words[0].startMs)
        assertEquals(2_000L, l0.words[0].endMs)
        assertEquals("gonna", l0.words[1].text)
        assertEquals("give", l0.words[2].text)
        assertEquals("(ooh)", l0.bgText)
        assertEquals(1, l0.background.size)
        assertEquals(3_600L, l0.background[0].startMs)
        assertEquals(4_400L, l0.background[0].endMs)

        val l1 = doc.lines[1]
        assertEquals(5_000L, l1.startMs)
        assertEquals("Hello world", l1.text)
        assertEquals("Singer Two", l1.singer)
        assertTrue(doc.isSecondarySinger(l1))

        val l2 = doc.lines[2]
        assertEquals("Whole line span", l2.text)
        assertEquals(1, l2.words.size)
        assertEquals(1, l2.words[0].parts.size)
    }

    @Test
    fun wordLevelTtmlIsWordSync() {
        val xml = """<tt xmlns="http://www.w3.org/ns/ttml"><body><div>
            <p begin="00:01.000" end="00:03.000"><span begin="00:01.000" end="00:01.500">Hello </span><span begin="00:01.500" end="00:03.000">world</span></p>
        </div></body></tt>"""
        val doc = TtmlParser.parse(xml)!!
        assertEquals(SyncLevel.WORD, doc.sync)
        assertEquals(2, doc.lines[0].words.size)
        assertEquals(1_500L, doc.lines[0].words[1].startMs)
        assertEquals(3_000L, doc.lines[0].endMs)
        assertEquals("Hello world", doc.lines[0].text)
    }

    @Test
    fun lineLevelTtmlWithoutSpans() {
        val xml = """<tt xmlns="http://www.w3.org/ns/ttml"><body><div>
            <p begin="00:01.000" end="00:03.000">Just a line</p>
            <p begin="00:04.000" end="00:06.000">Another line</p>
        </div></body></tt>"""
        val doc = TtmlParser.parse(xml)!!
        assertEquals(SyncLevel.LINE, doc.sync)
        assertEquals(2, doc.lines.size)
        assertEquals("Just a line", doc.lines[0].text)
        assertEquals("Another line", doc.lines[1].text)
        assertTrue(doc.lines[0].words[0].parts.isEmpty())
        assertEquals(1_000L, doc.lines[0].startMs)
        assertEquals(3_000L, doc.lines[0].endMs)
    }

    @Test
    fun parsesTimes() {
        assertEquals(90_500L, TtmlParser.parseTime("00:01:30.500"))
        assertEquals(76_656L, TtmlParser.parseTime("1:16.656"))
        assertEquals(12_500L, TtmlParser.parseTime("12.5"))
        assertEquals(12_500L, TtmlParser.parseTime("12,500"))
        assertEquals(5_500L, TtmlParser.parseTime("00:00:05:50"))
        assertEquals(500L, TtmlParser.parseTime("500ms"))
        assertEquals(12_500L, TtmlParser.parseTime("12.5s"))
        assertEquals(0L, TtmlParser.parseTime("0"))
        assertNull(TtmlParser.parseTime("abc"))
        assertNull(TtmlParser.parseTime(""))
        assertNull(TtmlParser.parseTime("-1:00.000"))
        assertNull(TtmlParser.parseTime("0:1:2:3:4"))
        assertNull(TtmlParser.parseTime("NaN"))
    }

    @Test
    fun detectsRtl() {
        assertTrue(TtmlParser.isRtlLang("ar"))
        assertTrue(TtmlParser.isRtlLang("he-IL"))
        assertTrue(TtmlParser.isRtlLang("fa_IR"))
        assertFalse(TtmlParser.isRtlLang("ja"))
        assertFalse(TtmlParser.isRtlLang("en-US"))
    }

    @Test
    fun rtlLanguageIsDetectedFromRoot() {
        val xml = """<tt xmlns="http://www.w3.org/ns/ttml" xml:lang="ar"><body><div>
            <p begin="00:01.000" end="00:02.000">مرحبا</p>
        </div></body></tt>"""
        val doc = TtmlParser.parse(xml)!!
        assertTrue(doc.rtl)
        assertEquals("ar", doc.language)
        assertEquals("مرحبا", doc.lines[0].text)
    }

    @Test
    fun nestedSyllablesInsideWordWrapper() {
        val xml = """<tt xmlns="http://www.w3.org/ns/ttml" xmlns:ttm="http://www.w3.org/ns/ttml#metadata"><body><div>
            <p begin="00:01.000" end="00:02.000"><span begin="00:01.000" end="00:02.000"><span begin="00:01.000" end="00:01.400">To</span><span begin="00:01.400" end="00:02.000">kyo </span></span><span begin="00:02.000" end="00:02.500">night</span></p>
        </div></body></tt>"""
        val doc = TtmlParser.parse(xml)!!
        assertEquals(SyncLevel.SYLLABLE, doc.sync)
        assertEquals("Tokyo night", doc.lines[0].text)
        assertEquals(2, doc.lines[0].words.size)
        assertEquals(2, doc.lines[0].words[0].parts.size)
        assertEquals("Tokyo", doc.lines[0].words[0].text)
    }

    @Test
    fun brBecomesSpaceAndLiteralTextIsKept() {
        val xml = """<tt xmlns="http://www.w3.org/ns/ttml"><body><div>
            <p begin="00:01.000" end="00:03.000">Hello<br/>world</p>
        </div></body></tt>"""
        val doc = TtmlParser.parse(xml)!!
        assertEquals(SyncLevel.LINE, doc.sync)
        assertEquals("Hello world", doc.lines[0].text)
        assertEquals(2, doc.lines[0].words.size)
        assertEquals("Hello", doc.lines[0].words[0].text)
        assertEquals("world", doc.lines[0].words[1].text)
    }

    @Test
    fun untimedLiteralPartsInheritWordRange() {
        val xml = """<tt xmlns="http://www.w3.org/ns/ttml"><body><div>
            <p begin="00:01.000" end="00:03.000">(<span begin="00:01.000" end="00:02.000">ooh</span>)</p>
        </div></body></tt>"""
        val doc = TtmlParser.parse(xml)!!
        val word = doc.lines[0].words[0]
        assertEquals("(ooh)", word.text)
        assertEquals(3, word.parts.size)
        assertFalse(word.parts[0].timed)
        assertTrue(word.parts[1].timed)
        assertFalse(word.parts[2].timed)
        assertEquals(1_000L, word.startMs)
        assertEquals(2_000L, word.endMs)
        assertEquals(1_000L, word.parts[0].startMs)
        assertEquals(2_000L, word.parts[0].endMs)
        assertEquals(1_000L, word.parts[2].startMs)
    }

    @Test
    fun backgroundRoleVariants() {
        val xml = """<tt xmlns="http://www.w3.org/ns/ttml" xmlns:ttm="http://www.w3.org/ns/ttml#metadata"><body><div>
            <p begin="00:01.000" end="00:03.000"><span begin="00:01.000" end="00:02.000">Main </span><span ttm:role="background"><span begin="00:02.000" end="00:02.800">(echo)</span></span></p>
        </div></body></tt>"""
        val doc = TtmlParser.parse(xml)!!
        assertEquals(1, doc.lines[0].words.size)
        assertEquals("Main", doc.lines[0].words[0].text)
        assertEquals("(echo)", doc.lines[0].bgText)
    }

    @Test
    fun missingLineBoundsAreResolvedFromWords() {
        val xml = """<tt xmlns="http://www.w3.org/ns/ttml"><body><div>
            <p><span begin="00:02.000" end="00:02.500">One </span><span begin="00:02.500" end="00:03.000">two</span></p>
            <p begin="00:04.000"><span begin="00:04.000" end="00:05.000">Three</span></p>
        </div></body></tt>"""
        val doc = TtmlParser.parse(xml)!!
        val l0 = doc.lines[0]
        // Début pris sur le premier mot daté, fin prise sur le début de la ligne suivante.
        assertEquals(2_000L, l0.startMs)
        assertEquals(4_000L, l0.endMs)
        val l1 = doc.lines[1]
        // Sans fin explicite : dernier mot + 1,2 s au minimum.
        assertEquals(4_000L, l1.startMs)
        assertEquals(5_200L, l1.endMs)
        assertEquals("Three", l1.text)
    }

    @Test
    fun malformedOrEmptyDocumentsReturnNull() {
        assertNull(TtmlParser.parse("not xml at all"))
        assertNull(TtmlParser.parse("<tt xmlns=\"http://www.w3.org/ns/ttml\"></tt>"))
        assertNull(TtmlParser.parse("<foo/>"))
        assertNull(TtmlParser.parse(""))
    }

    @Test
    fun bomAndCommentsAreIgnored() {
        val xml = "\uFEFF<?xml version=\"1.0\"?><tt xmlns=\"http://www.w3.org/ns/ttml\"><!-- comment --><body><div><p begin=\"1\" end=\"2\">Line</p></div></body></tt>"
        val doc = TtmlParser.parse(xml)!!
        assertEquals("Line", doc.lines[0].text)
        assertEquals(1_000L, doc.lines[0].startMs)
        assertEquals(2_000L, doc.lines[0].endMs)
    }
}
