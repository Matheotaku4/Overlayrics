package io.github.matheotaku4.overlayrics.lyrics

/**
 * Niveau de synchronisation d'un document de paroles.
 * L'ordre compte : un niveau plus élevé est toujours préféré à un niveau plus
 * bas quand plusieurs fournisseurs proposent un résultat (comme sur le bureau).
 */
enum class SyncLevel(val rank: Int) {
    PLAIN(0),
    LINE(1),
    WORD(2),
    SYLLABLE(3);

    val isSynced: Boolean get() = this != PLAIN

    companion object {
        fun fromName(name: String): SyncLevel? = entries.firstOrNull { it.name == name }
    }
}

/** Format d'origine du document de paroles. */
enum class LyricsFormat(val label: String) {
    PLAIN("Texte"),
    LRC("LRC"),
    ENHANCED_LRC("LRC enrichi"),
    TTML("TTML"),
    KPOE("KPoe");

    companion object {
        fun fromName(name: String): LyricsFormat =
            entries.firstOrNull { it.name == name } ?: PLAIN
    }
}

/**
 * Une syllabe (ou un fragment daté) d'un mot. `timed = false` marque un
 * fragment littéral sans horodatage (par exemple une parenthèse hors des
 * plages datées) : il hérite de la plage du mot qui le contient.
 */
data class LyricPart(
    val text: String,
    val startMs: Long,
    val endMs: Long,
    val timed: Boolean = true,
)

/**
 * Un mot d'une ligne. `parts` est vide quand la source n'a qu'un horodatage
 * de ligne (la ligne entière est alors un seul mot synchronisé).
 */
data class LyricWord(
    val text: String,
    val startMs: Long,
    val endMs: Long,
    val parts: List<LyricPart> = emptyList(),
) {
    fun hasParts(): Boolean = parts.any { it.timed }
}

/**
 * Attribution qui reste toujours visible quand les paroles viennent d'Unison,
 * de YouLyPlus ou de lrc.red.
 */
data class SourceCredit(
    val service: String,
    val url: String,
    val submitter: String? = null,
    val submitterUrl: String? = null,
) {
    /** Texte affiché en bas des paroles, ex. `Lyrics from Unison · submitted by boidu`. */
    fun text(): String {
        val name = submitter?.trim().orEmpty()
        return if (name.isNotEmpty()) {
            "Lyrics from $service · submitted by $name"
        } else {
            "Lyrics from $service"
        }
    }
}

/** Une ligne de paroles (ou une rupture instrumentale). */
data class LyricLine(
    val startMs: Long,
    val endMs: Long,
    val text: String = "",
    val words: List<LyricWord> = emptyList(),
    val background: List<LyricWord> = emptyList(),
    val agent: String? = null,
    val singer: String? = null,
    val instrumental: Boolean = false,
) {
    val bgText: String get() = background.joinToString(" ") { it.text }

    companion object {
        fun instrumental(startMs: Long, endMs: Long): LyricLine =
            LyricLine(startMs = startMs, endMs = endMs, instrumental = true)
    }
}

/** Document de paroles prêt à afficher, indépendant du fournisseur. */
data class LyricsDoc(
    val sync: SyncLevel,
    val lines: List<LyricLine>,
    val instrumentalOnly: Boolean = false,
    val sourceId: String = "",
    val sourceLabel: String = "",
    /** Attribution obligatoire de la source (Unison, YouLyPlus, lrc.red). */
    val credit: SourceCredit? = null,
    val title: String? = null,
    val artist: String? = null,
    val album: String? = null,
    val durationMs: Long? = null,
    val format: LyricsFormat = LyricsFormat.PLAIN,
    val language: String? = null,
    val rtl: Boolean = false,
    val duet: Boolean = false,
    val primaryAgent: String? = null,
) {
    val isEmpty: Boolean get() = lines.isEmpty() && !instrumentalOnly

    /** Texte du crédit à dessiner sous les paroles, ou null si aucun. */
    fun creditText(showGeneric: Boolean): String? {
        credit?.let { if (it.service.isNotBlank()) return it.text() }
        if (showGeneric && sourceLabel.isNotBlank()) return "Paroles : $sourceLabel"
        return null
    }

    /** Extrait en texte brut pour la liste des candidats. */
    fun preview(maxLines: Int = 3): String {
        val out = ArrayList<String>(maxLines)
        for (line in lines) {
            if (line.instrumental) continue
            val t = line.text.trim()
            if (t.isEmpty()) continue
            out.add(t)
            if (out.size >= maxLines) break
        }
        return out.joinToString("\n")
    }

    /**
     * Silences instrumentaux (intro, interlude, outro) d'au moins `minGapMs`.
     * Vide pour un document non synchronisé ou instrumental seul. Mêmes règles
     * que `LyricsDoc::instrumental_gaps` du bureau.
     */
    fun instrumentalGaps(minGapMs: Long, trackDurationMs: Long? = null): List<Pair<Long, Long>> {
        if (!sync.isSynced || instrumentalOnly) return emptyList()
        val gaps = ArrayList<Pair<Long, Long>>()
        var cursor = 0L
        for (line in lines) {
            if (line.instrumental) {
                if (line.endMs > cursor) cursor = line.endMs
                continue
            }
            if (line.startMs > cursor && line.startMs - cursor >= minGapMs) {
                gaps.add(cursor to line.startMs)
            }
            if (line.endMs > cursor) cursor = line.endMs
        }
        val dur = trackDurationMs
        if (dur != null && dur > cursor && dur - cursor >= minGapMs) {
            gaps.add(cursor to dur)
        }
        return gaps
    }

    /**
     * Recalcule les champs dérivés : texte des mots et des lignes, plages des
     * mots d'après leurs fragments datés, détection de duo.
     */
    fun refreshed(): LyricsDoc {
        val newLines = lines.map { line ->
            if (line.instrumental) return@map line
            fun refreshWord(w: LyricWord): LyricWord {
                var text = w.text
                if (w.parts.isNotEmpty()) text = w.parts.joinToString("") { it.text }
                var start = w.startMs
                var end = w.endMs
                val timed = w.parts.filter { it.timed }
                if (timed.isNotEmpty()) {
                    start = timed.minOf { it.startMs }
                    end = timed.maxOf { it.endMs }.coerceAtLeast(start)
                }
                if (end < start) end = start
                return w.copy(text = text, startMs = start, endMs = end)
            }
            val words = line.words.map(::refreshWord)
            val background = line.background.map(::refreshWord)
            val text = if (words.isNotEmpty()) collapseSpaces(words.joinToString(" ") { it.text }) else line.text
            val bgText = collapseSpaces(background.joinToString(" ") { it.text })
            line.copy(
                words = words,
                background = background,
                text = text,
                // Le texte des chœurs n'est pas stocké séparément : `bgText` le recalcule.
                endMs = line.endMs,
            ).also { _ -> bgText }
        }
        val counts = LinkedHashMap<String, Int>()
        for (line in newLines) {
            val agent = line.agent ?: continue
            if (isGroupAgent(agent)) continue
            counts[agent] = (counts[agent] ?: 0) + 1
        }
        val primary = when {
            counts.containsKey("v1") -> "v1"
            counts.isNotEmpty() -> counts.maxByOrNull { it.value }?.key
            else -> null
        }
        return copy(
            lines = newLines,
            duet = counts.size >= 2,
            primaryAgent = primary,
        )
    }

    /** Vrai pour un chanteur secondaire d'un duo (aligné à droite sur le bureau). */
    fun isSecondarySinger(line: LyricLine): Boolean {
        if (!duet) return false
        val a = line.agent ?: return false
        val p = primaryAgent ?: return false
        return a != p && !isGroupAgent(a)
    }

    companion object {
        /** Identifiants d'agents de groupe (`v1000`, `v2000`) : chantent avec tout le monde. */
        fun isGroupAgent(agent: String): Boolean = agent == "v1000" || agent == "v2000"

        fun collapseSpaces(s: String): String {
            val sb = StringBuilder(s.length)
            var lastSpace = false
            for (ch in s.trim()) {
                if (ch.isWhitespace()) {
                    if (!lastSpace) sb.append(' ')
                    lastSpace = true
                } else {
                    sb.append(ch)
                    lastSpace = false
                }
            }
            return sb.toString()
        }
    }
}
