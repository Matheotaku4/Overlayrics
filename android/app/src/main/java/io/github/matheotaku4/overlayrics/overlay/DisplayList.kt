package io.github.matheotaku4.overlayrics.overlay

import io.github.matheotaku4.overlayrics.lyrics.LyricLine
import io.github.matheotaku4.overlayrics.lyrics.LyricsDoc

/** Élément affiché dans l'overlay : une ligne de paroles ou une note instrumentale. */
sealed interface DisplayItem {
    val startMs: Long
    val endMs: Long
}

data class LyricItem(val line: LyricLine, override val startMs: Long, override val endMs: Long) : DisplayItem
data class NoteItem(override val startMs: Long, override val endMs: Long) : DisplayItem

/**
 * Construit la liste affichée : lignes de paroles et, si demandé, silences
 * instrumentaux (intro, interlude, outro d'au moins `minGapMs`) comme notes ♪.
 * Mêmes règles que `LyricsDoc::instrumental_gaps` du bureau.
 */
object DisplayList {
    const val DEFAULT_GAP_MS = 6_000L

    fun build(
        doc: LyricsDoc,
        showInstrumental: Boolean,
        durationMs: Long?,
        minGapMs: Long = DEFAULT_GAP_MS,
    ): List<DisplayItem> {
        if (doc.instrumentalOnly) {
            // Un morceau instrumental seul suit l'option « Notes pendant les silences ».
            if (!showInstrumental) return emptyList()
            return listOf(NoteItem(0L, maxOf(durationMs ?: doc.durationMs ?: 0L, 1L)))
        }
        if (doc.lines.isEmpty()) return emptyList()
        val dur = durationMs ?: doc.durationMs
        val gaps = if (showInstrumental && doc.sync.isSynced) {
            instrumentalGaps(doc, dur, minGapMs)
        } else {
            emptyList()
        }
        val out = ArrayList<DisplayItem>(doc.lines.size + gaps.size)
        var g = 0
        for (line in doc.lines) {
            while (g < gaps.size && gaps[g].first < line.startMs) {
                out.add(NoteItem(gaps[g].first, gaps[g].second))
                g++
            }
            out.add(LyricItem(line, line.startMs, line.endMs))
        }
        while (g < gaps.size) {
            out.add(NoteItem(gaps[g].first, gaps[g].second))
            g++
        }
        return out
    }

    private fun instrumentalGaps(doc: LyricsDoc, durationMs: Long?, minGapMs: Long): List<Pair<Long, Long>> {
        val gaps = ArrayList<Pair<Long, Long>>()
        var cursor = 0L
        for (line in doc.lines) {
            if (line.startMs > cursor && line.startMs - cursor >= minGapMs) {
                gaps.add(cursor to line.startMs)
            }
            if (line.endMs > cursor) cursor = line.endMs
        }
        if (durationMs != null && durationMs > cursor && durationMs - cursor >= minGapMs) {
            gaps.add(cursor to durationMs)
        }
        return gaps
    }

    /** Index du dernier élément commencé à `positionMs`, ou -1 avant le premier. */
    fun indexAt(items: List<DisplayItem>, positionMs: Long): Int {
        var lo = 0
        var hi = items.size - 1
        var found = -1
        while (lo <= hi) {
            val mid = (lo + hi) ushr 1
            if (items[mid].startMs <= positionMs) {
                found = mid
                lo = mid + 1
            } else {
                hi = mid - 1
            }
        }
        return found
    }
}
