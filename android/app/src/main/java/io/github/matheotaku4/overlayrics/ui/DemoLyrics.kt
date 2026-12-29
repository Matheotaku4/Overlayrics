package io.github.matheotaku4.overlayrics.ui

import io.github.matheotaku4.overlayrics.lyrics.LyricLine
import io.github.matheotaku4.overlayrics.lyrics.LyricPart
import io.github.matheotaku4.overlayrics.lyrics.LyricWord
import io.github.matheotaku4.overlayrics.lyrics.LyricsDoc
import io.github.matheotaku4.overlayrics.lyrics.SourceCredit
import io.github.matheotaku4.overlayrics.lyrics.SyncLevel

/**
 * Paroles de démonstration pour l'aperçu des réglages : texte inventé, daté
 * mot à mot avec quelques mots en syllabes, chœur secondaire, interlude
 * instrumental de plus de 6 s et crédit de source : de quoi voir toutes les
 * animations (balayage, halo, vague de lettres, focus, défilement, points ♪).
 */
object DemoLyrics {
    const val VERSION = 1

    val doc: LyricsDoc by lazy { build() }

    private fun build(): LyricsDoc {
        val texts = listOf(
            Triple("La lumière danse sur les toits", 0L, null),
            Triple("et la ville respire plus bas", 3_000L, null),
            Triple("Chaque mot trouve sa place", 12_200L, "v2"),
            Triple("quand la nuit ralentit le tempo", 15_200L, null),
        )
        val lines = ArrayList<LyricLine>(texts.size)
        for ((text, start, agent) in texts) {
            val tokens = text.split(' ')
            val step = 360L
            val words = tokens.mapIndexed { index, token ->
                val wordStart = start + index * step
                val wordEnd = if (index + 1 < tokens.size) wordStart + step else start + tokens.size * step + 350L
                if (index == 1) {
                    // Deuxième mot en syllabes (TTML / Better Lyrics)
                    val mid = wordStart + (wordEnd - wordStart) / 2
                    val half = token.length / 2
                    if (half in 1 until token.length) {
                        LyricWord(
                            text = token,
                            startMs = wordStart,
                            endMs = wordEnd,
                            parts = listOf(
                                LyricPart(token.substring(0, half), wordStart, mid, true),
                                LyricPart(token.substring(half), mid, wordEnd, true),
                            ),
                        )
                    } else {
                        LyricWord(token, wordStart, wordEnd)
                    }
                } else {
                    LyricWord(token, wordStart, wordEnd)
                }
            }
            lines.add(
                LyricLine(
                    startMs = start,
                    endMs = words.last().endMs,
                    text = text,
                    words = words,
                    agent = agent,
                ),
            )
        }
        val lastEnd = lines.last().endMs
        return LyricsDoc(
            sync = SyncLevel.WORD,
            lines = lines,
            sourceId = "demo",
            sourceLabel = "Démo",
            credit = SourceCredit("Unison", "https://unison.betterlyrics.org", "overlayrics"),
            title = "Démo des animations",
            artist = "Overlayrics",
            durationMs = lastEnd + 3_000L,
        ).refreshed()
    }
}
