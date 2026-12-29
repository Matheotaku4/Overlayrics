package io.github.matheotaku4.overlayrics

import io.github.matheotaku4.overlayrics.lyrics.LyricLine
import io.github.matheotaku4.overlayrics.lyrics.LyricWord
import io.github.matheotaku4.overlayrics.lyrics.LyricsDoc
import io.github.matheotaku4.overlayrics.lyrics.SyncLevel
import io.github.matheotaku4.overlayrics.overlay.DisplayList
import io.github.matheotaku4.overlayrics.overlay.LyricItem
import io.github.matheotaku4.overlayrics.overlay.NoteItem
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class DisplayListTest {
    private fun line(start: Long, end: Long, text: String) = LyricLine(
        startMs = start,
        endMs = end,
        text = text,
        words = listOf(LyricWord(text, start, end)),
    )

    private val synced = LyricsDoc(
        sync = SyncLevel.LINE,
        lines = listOf(line(9_000L, 12_000L, "a"), line(20_000L, 23_000L, "b")),
    )

    @Test
    fun insertsIntroInterludeAndOutroNotes() {
        val items = DisplayList.build(synced, showInstrumental = true, durationMs = 32_000L)
        assertEquals(5, items.size)
        assertTrue(items[0] is NoteItem)
        assertEquals(0L, items[0].startMs)
        assertEquals(9_000L, items[0].endMs)
        assertTrue(items[1] is LyricItem)
        assertEquals(9_000L, items[1].startMs)
        assertTrue(items[2] is NoteItem)
        assertEquals(12_000L, items[2].startMs)
        assertEquals(20_000L, items[2].endMs)
        assertTrue(items[3] is LyricItem)
        assertTrue(items[4] is NoteItem)
        assertEquals(23_000L, items[4].startMs)
        assertEquals(32_000L, items[4].endMs)
    }

    @Test
    fun hidesNotesWhenInstrumentalDisabled() {
        val items = DisplayList.build(synced, showInstrumental = false, durationMs = 32_000L)
        assertEquals(2, items.size)
        assertTrue(items.all { it is LyricItem })
    }

    @Test
    fun usesDocDurationWhenNoneGiven() {
        val doc = synced.copy(durationMs = 30_000L)
        val items = DisplayList.build(doc, showInstrumental = true, durationMs = null)
        val last = items.last()
        assertTrue(last is NoteItem)
        assertEquals(30_000L, last.endMs)
    }

    @Test
    fun ignoresGapsShorterThanSixSecondsOrExactlyAtThreshold() {
        val doc = LyricsDoc(
            sync = SyncLevel.LINE,
            lines = listOf(line(0L, 4_000L, "a"), line(9_999L, 12_000L, "b"), line(18_000L, 20_000L, "c")),
        )
        // 4 000 -> 9 999 : 5 999 ms, pas de note ; 12 000 -> 18 000 : 6 000 ms, note.
        val items = DisplayList.build(doc, showInstrumental = true, durationMs = null)
        assertEquals(listOf(LyricItem::class, LyricItem::class, NoteItem::class, LyricItem::class), items.map { it::class })
        assertEquals(12_000L, items[2].startMs)
        assertEquals(18_000L, items[2].endMs)
    }

    @Test
    fun unsyncedLyricsNeverGetInstrumentalNotes() {
        val plain = LyricsDoc(
            sync = SyncLevel.PLAIN,
            lines = listOf(line(0L, 4_000L, "a"), line(8_000L, 12_000L, "b")),
            durationMs = 40_000L,
        )
        val items = DisplayList.build(plain, showInstrumental = true, durationMs = 40_000L)
        assertEquals(2, items.size)
        assertTrue(items.all { it is LyricItem })
    }

    @Test
    fun instrumentalOnlyDocIsASingleNoteWhenNotesAreEnabled() {
        val doc = LyricsDoc(sync = SyncLevel.PLAIN, lines = emptyList(), instrumentalOnly = true, durationMs = 200_000L)
        val items = DisplayList.build(doc, showInstrumental = true, durationMs = 200_000L)
        assertEquals(1, items.size)
        val note = items[0]
        assertTrue(note is NoteItem)
        assertEquals(0L, note.startMs)
        assertEquals(200_000L, note.endMs)
    }

    @Test
    fun instrumentalOnlyDocIsHiddenWhenNotesAreDisabled() {
        val doc = LyricsDoc(sync = SyncLevel.PLAIN, lines = emptyList(), instrumentalOnly = true, durationMs = 200_000L)
        val items = DisplayList.build(doc, showInstrumental = false, durationMs = 200_000L)
        assertTrue(items.isEmpty())
    }

    @Test
    fun emptyDocGivesEmptyList() {
        assertTrue(DisplayList.build(LyricsDoc(SyncLevel.PLAIN, emptyList()), true, null).isEmpty())
    }

    @Test
    fun indexAtFindsLastStartedItem() {
        val items = DisplayList.build(synced, showInstrumental = true, durationMs = 32_000L)
        // items : note 0..9 000, ligne 9 000..12 000, note 12 000..20 000, ligne 20 000..23 000, note 23 000..32 000
        assertEquals(-1, DisplayList.indexAt(items, -1L))
        assertEquals(0, DisplayList.indexAt(items, 0L))
        assertEquals(0, DisplayList.indexAt(items, 8_999L))
        assertEquals(1, DisplayList.indexAt(items, 9_000L))
        assertEquals(1, DisplayList.indexAt(items, 11_999L))
        assertEquals(2, DisplayList.indexAt(items, 12_000L))
        assertEquals(3, DisplayList.indexAt(items, 20_000L))
        assertEquals(4, DisplayList.indexAt(items, 23_000L))
        assertEquals(4, DisplayList.indexAt(items, 999_000L))
        assertEquals(-1, DisplayList.indexAt(emptyList(), 1_000L))
        assertFalse(items.isEmpty())
    }
}
