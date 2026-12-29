package io.github.matheotaku4.overlayrics.ui

import io.github.matheotaku4.overlayrics.lyrics.LyricLine
import io.github.matheotaku4.overlayrics.lyrics.LyricWord
import io.github.matheotaku4.overlayrics.lyrics.LyricsDoc
import io.github.matheotaku4.overlayrics.lyrics.SyncLevel

/**
 * Paroles de démonstration pour l'aperçu des réglages : texte inventé, daté
 * mot à mot, avec un interlude instrumental de plus de 6 s entre les deux
 * paires de lignes (la note ♪ apparaît si l'option est active).
 */
object DemoLyrics {
    val doc: LyricsDoc by lazy { build() }

    private fun build(): LyricsDoc {
        val texts = listOf(
            "La lumière danse sur les toits" to 0L,
            "et la ville respire plus bas" to 3_000L,
            "Chaque mot trouve sa place" to 12_200L,
            "quand la nuit ralentit le tempo" to 15_200L,
        )
        val lines = ArrayList<LyricLine>(texts.size)
        for ((text, start) in texts) {
            val tokens = text.split(' ')
            val step = 360L
            val words = tokens.mapIndexed { index, token ->
                val wordStart = start + index * step
                val wordEnd = if (index + 1 < tokens.size) {
                    wordStart + step
                } else {
                    start + tokens.size * step + 350L
                }
                LyricWord(token, wordStart, wordEnd)
            }
            lines.add(LyricLine(start, words.last().endMs, text, words))
        }
        val lastEnd = lines.last().endMs
        return LyricsDoc(
            sync = SyncLevel.WORD,
            lines = lines,
            sourceLabel = "démo",
            durationMs = lastEnd + 3_000L,
        )
    }
}
