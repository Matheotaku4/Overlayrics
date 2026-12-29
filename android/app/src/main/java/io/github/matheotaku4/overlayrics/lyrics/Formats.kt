package io.github.matheotaku4.overlayrics.lyrics

/**
 * Choix du parseur selon un format explicite ou le contenu, porté de
 * `crates/core/src/parse/mod.rs` (`parse_format`, `parse_auto`,
 * `parse_imported`).
 */
object Formats {
    const val SOURCE_LOCAL_FILE = "file"
    const val LABEL_LOCAL_FILE = "Fichier local"

    /**
     * Analyse selon un nom de format explicite (`ttml`, `xml`, `lrc`,
     * `enhanced`, `richsync`, `plain`, `text`, `txt`). Un format inconnu est
     * détecté automatiquement depuis le contenu. Retourne null si aucune
     * parole exploitable.
     */
    fun parseFormat(content: String, format: String): LyricsDoc? {
        return when (format.trim().lowercase()) {
            "ttml", "xml" -> TtmlParser.parse(content)
            "lrc", "enhanced", "richsync" -> LrcParser.parse(content)
            "plain", "text", "txt" -> {
                val doc = LrcParser.parsePlain(content)
                if (doc.lines.isEmpty()) null else doc
            }
            else -> parseAuto(content, null)
        }
    }

    /**
     * Analyse sans connaître le format à l'avance : TTML (extension `.ttml` /
     * `.xml` ou contenu qui ressemble à du TTML), puis LRC (horodatages en
     * début de ligne), puis texte simple. Retourne null si le document ne
     * contient aucune ligne.
     */
    fun parseAuto(content: String, fileName: String?): LyricsDoc? {
        val stripped = content.trimStart('\uFEFF')
        val trimmed = stripped.trimStart()
        val ext = fileName?.substringAfterLast('.', "")?.lowercase().orEmpty()
        val looksTtml = trimmed.startsWith("<tt") ||
            (trimmed.startsWith("<?xml") && stripped.contains("<tt")) ||
            (trimmed.startsWith("<") && stripped.contains("</tt>"))
        if (ext == "ttml" || ext == "xml" || looksTtml) {
            val doc = TtmlParser.parse(stripped)
            if (doc != null && doc.lines.isNotEmpty()) return doc
            if (ext == "ttml" || ext == "xml") return null
        }
        if (LrcParser.looksLikeLrc(stripped)) {
            val doc = LrcParser.parse(stripped)
            if (doc != null && doc.lines.isNotEmpty()) return doc
        }
        val plain = LrcParser.parsePlain(stripped)
        if (plain.lines.isEmpty()) return null
        return plain
    }

    /**
     * Analyse un fichier importé (`.lrc`, `.ttml`, `.xml`, `.txt`) et marque
     * sa source « fichier local ». Retourne null si le fichier est illisible
     * ou vide.
     */
    fun detectAndParse(content: String, filename: String?): LyricsDoc? {
        val doc = parseAuto(content, filename) ?: return null
        return doc.copy(
            sourceId = SOURCE_LOCAL_FILE,
            sourceLabel = LABEL_LOCAL_FILE,
        )
    }
}
