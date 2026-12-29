package io.github.matheotaku4.overlayrics

import io.github.matheotaku4.overlayrics.lyrics.Formats
import io.github.matheotaku4.overlayrics.lyrics.LyricsFormat
import io.github.matheotaku4.overlayrics.lyrics.SyncLevel
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Test

class FormatsTest {
    private val ttml = """<tt xmlns="http://www.w3.org/ns/ttml"><body><div>
        <p begin="00:01.000" end="00:03.000">Hello world</p>
    </div></body></tt>"""

    private val lrc = "[00:01.00]Hello\n[00:04.00]World\n"

    @Test
    fun parseFormatUsesExplicitParser() {
        val fromTtml = Formats.parseFormat(ttml, "ttml")!!
        assertEquals(LyricsFormat.TTML, fromTtml.format)
        assertEquals(SyncLevel.LINE, fromTtml.sync)
        assertEquals("Hello world", fromTtml.lines[0].text)

        val fromXml = Formats.parseFormat(ttml, "XML")!!
        assertEquals(LyricsFormat.TTML, fromXml.format)

        val fromLrc = Formats.parseFormat(lrc, "lrc")!!
        assertEquals(SyncLevel.LINE, fromLrc.sync)
        assertEquals(2, fromLrc.lines.size)
        assertEquals("Hello", fromLrc.lines[0].text)

        val fromPlain = Formats.parseFormat("First line\nSecond line\n", "plain")!!
        assertEquals(SyncLevel.PLAIN, fromPlain.sync)
        assertEquals(2, fromPlain.lines.size)
        assertEquals("First line", fromPlain.lines[0].text)
    }

    @Test
    fun parseFormatUnknownFallsBackToAutoDetection() {
        val doc = Formats.parseFormat(lrc, "whatever")!!
        assertEquals(2, doc.lines.size)
        assertEquals(SyncLevel.LINE, doc.sync)
        assertEquals(LyricsFormat.TTML, Formats.parseFormat(ttml, "autre")!!.format)
    }

    @Test
    fun parseFormatReturnsNullOnEmptyInput() {
        assertNull(Formats.parseFormat("", "ttml"))
        assertNull(Formats.parseFormat("   \n\n", "plain"))
        assertNull(Formats.parseFormat("", "lrc"))
    }

    @Test
    fun parseAutoDetectsTtmlByContent() {
        val doc = Formats.parseAuto("  \n$ttml", null)!!
        assertEquals(LyricsFormat.TTML, doc.format)
        assertEquals("Hello world", doc.lines[0].text)
    }

    @Test
    fun parseAutoUsesExtensionForTtml() {
        val doc = Formats.parseAuto(ttml, "song.ttml")!!
        assertEquals(LyricsFormat.TTML, doc.format)
        assertNull(Formats.parseAuto("not xml", "broken.ttml"))
    }

    @Test
    fun parseAutoDetectsLrcThenPlain() {
        val synced = Formats.parseAuto(lrc, "song.lrc")!!
        assertEquals(SyncLevel.LINE, synced.sync)
        assertEquals(2, synced.lines.size)

        val plain = Formats.parseAuto("Just words\nNo timing here\n", "notes.txt")!!
        assertEquals(SyncLevel.PLAIN, plain.sync)
        assertEquals(2, plain.lines.size)
        assertEquals("Just words", plain.lines[0].text)
    }

    @Test
    fun detectAndParseStampsLocalFileSourceAndKeepsFormat() {
        val ttmlDoc = Formats.detectAndParse(ttml, "lyrics.ttml")!!
        assertEquals("file", ttmlDoc.sourceId)
        assertEquals("Fichier local", ttmlDoc.sourceLabel)
        assertEquals(LyricsFormat.TTML, ttmlDoc.format)
        assertNotNull(ttmlDoc.lines.firstOrNull())

        val lrcDoc = Formats.detectAndParse(lrc, "lyrics.lrc")!!
        assertEquals("file", lrcDoc.sourceId)
        assertEquals("Fichier local", lrcDoc.sourceLabel)
        assertEquals(2, lrcDoc.lines.size)

        val plainDoc = Formats.detectAndParse("A line\nAnother line\n", null)!!
        assertEquals("file", plainDoc.sourceId)
        assertEquals(SyncLevel.PLAIN, plainDoc.sync)
        assertEquals("A line", plainDoc.lines[0].text)
    }

    @Test
    fun detectAndParseReturnsNullForEmptyOrInvalidFiles() {
        assertNull(Formats.detectAndParse("", "empty.lrc"))
        assertNull(Formats.detectAndParse("   \n", null))
        assertNull(Formats.detectAndParse("not xml", "bad.ttml"))
    }
}
