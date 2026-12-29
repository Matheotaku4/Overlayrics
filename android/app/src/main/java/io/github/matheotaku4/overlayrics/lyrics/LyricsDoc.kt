package io.github.matheotaku4.overlayrics.lyrics

/** Niveau de synchronisation d'un document de paroles. */
enum class SyncLevel(val rank: Int) {
    PLAIN(0),
    LINE(1),
    WORD(2);

    val isSynced: Boolean get() = this != PLAIN
}

/** Un mot (ou un fragment daté) d'une ligne. */
data class LyricWord(val text: String, val startMs: Long, val endMs: Long)

/** Une ligne de paroles, avec ses mots datés (un seul mot = ligne entière si ligne seule). */
data class LyricLine(val startMs: Long, val endMs: Long, val text: String, val words: List<LyricWord>)

/** Document de paroles prêt à afficher, indépendant du fournisseur. */
data class LyricsDoc(
    val sync: SyncLevel,
    val lines: List<LyricLine>,
    val instrumentalOnly: Boolean = false,
    val sourceId: String = "",
    val sourceLabel: String = "",
    /** Crédit obligatoire de la source (lrc.red), toujours affiché. */
    val credit: String? = null,
    val title: String? = null,
    val artist: String? = null,
    val album: String? = null,
    val durationMs: Long? = null,
) {
    val isEmpty: Boolean get() = lines.isEmpty() && !instrumentalOnly

    /** Texte du crédit à dessiner sous les paroles, ou null si aucun. */
    fun creditText(showGeneric: Boolean): String? {
        credit?.takeIf { it.isNotBlank() }?.let { return it }
        if (showGeneric && sourceLabel.isNotBlank()) return "Paroles : $sourceLabel"
        return null
    }
}
