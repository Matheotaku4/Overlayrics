package io.github.matheotaku4.overlayrics.lyrics

/**
 * Analyseur LRC, LRC enrichi (horodatages de mots `<mm:ss.xx>`) et texte
 * simple. Portage de `crates/core/src/parse/lrc.rs` : mêmes règles
 * d'horodatage, de décalage `[offset:]`, de fin de ligne (6 s, sinon 4 s) et
 * de repli en texte simple. N'invente jamais d'horodatage de mot.
 */
object LrcParser {
    private const val MAX_LINE_END_MS = 6_000L
    private const val BOUNDED_LINE_MS = 4_000L

    private data class Part(val text: String, val startMs: Long)

    private sealed interface Body {
        data class Plain(val text: String) : Body
        data class Timed(val parts: List<Part>) : Body
    }

    private data class RawEntry(val startMs: Long, val body: Body)

    /** Analyse un horodatage LRC : `mm:ss`, `mm:ss.xx`, `mm:ss.xxx`, `mm:ss:xx`. */
    fun parseTimestamp(body: String): Long? {
        val s = body.trim()
        if (s.isEmpty()) return null
        val parts = s.split(':')
        if (parts.size !in 2..3) return null
        val mins = parts[0].trim().toLongOrNull() ?: return null
        val secStr = parts[1].trim()
        val secPart: String
        val fracPart: String?
        if (parts.size == 3) {
            secPart = secStr
            fracPart = parts[2].trim()
        } else {
            val idx = secStr.indexOfFirst { it == '.' || it == ',' }
            if (idx >= 0) {
                secPart = secStr.substring(0, idx)
                fracPart = secStr.substring(idx + 1)
            } else {
                secPart = secStr
                fracPart = null
            }
        }
        val secs = secPart.trim().toLongOrNull() ?: return null
        if (secs >= 60) return null
        val millis = if (fracPart == null) {
            0L
        } else {
            val digits = fracPart.filter { it in '0'..'9' }
            if (digits.isEmpty()) return null
            val d = if (digits.length > 3) digits.substring(0, 3) else digits
            val value = d.toLongOrNull() ?: return null
            when (d.length) {
                1 -> value * 100
                2 -> value * 10
                3 -> value
                else -> return null
            }
        }
        return (mins * 60 + secs) * 1000 + millis
    }

    /** Le texte contient-il au moins un horodatage LRC en début de ligne ? */
    fun looksLikeLrc(content: String): Boolean = content.lineSequence().any { raw ->
        val t = raw.trimStart()
        if (!t.startsWith("[")) return@any false
        val end = t.indexOf(']', 1)
        if (end < 0) return@any false
        parseTimestamp(t.substring(1, end)) != null
    }

    /**
     * Analyse un document LRC ou enrichi. Retourne null si le document ne
     * contient aucune ligne exploitable.
     */
    fun parse(content: String): LyricsDoc? {
        var metaTitle: String? = null
        var metaArtist: String? = null
        var metaAlbum: String? = null
        var offsetMs = 0L
        val entries = ArrayList<RawEntry>()
        val untimed = ArrayList<String>()
        var enhanced = false

        for (rawLine in content.trimStart('\uFEFF').lines()) {
            val line = rawLine.trim()
            if (line.isEmpty()) continue
            var rest = line
            val times = ArrayList<Long>()
            var metaTag = false
            while (rest.startsWith("[")) {
                val close = rest.indexOf(']', 1)
                if (close < 0) break
                val tag = rest.substring(1, close)
                val ts = parseTimestamp(tag)
                if (ts != null) {
                    times.add(ts)
                    rest = rest.substring(close + 1).trimStart()
                    continue
                }
                val colon = tag.indexOf(':')
                if (colon >= 0) {
                    val key = tag.substring(0, colon).trim().lowercase()
                    val value = tag.substring(colon + 1).trim()
                    when (key) {
                        "ar", "artist" -> metaArtist = value
                        "ti", "title" -> metaTitle = value
                        "al", "album" -> metaAlbum = value
                        "offset", "o" -> value.toLongOrNull()?.let { offsetMs = it }
                        "lang", "language" -> Unit
                        else -> Unit
                    }
                    metaTag = true
                    rest = rest.substring(close + 1).trimStart()
                    continue
                }
                break
            }
            if (times.isEmpty()) {
                if (!metaTag && rest.trim().isNotEmpty()) untimed.add(line)
                continue
            }
            val text = rest.trim()
            if (text.isEmpty()) continue
            val body = parseBody(text)
            if (body is Body.Timed) enhanced = true
            for (t in times) entries.add(RawEntry(t, body))
        }

        if (entries.isEmpty()) {
            // Aucune ligne datée : le texte non horodaté devient un document
            // simple ; un fichier qui ne contient que des étiquettes ou des
            // horodatages vides n'a rien à afficher.
            if (untimed.isEmpty()) return null
            val plain = parsePlain(untimed.joinToString("\n"))
            if (plain.lines.isEmpty()) return null
            return plain.copy(title = metaTitle, artist = metaArtist, album = metaAlbum)
        }

        val shifted = if (offsetMs == 0L) {
            entries
        } else {
            entries.map { it.copy(startMs = applyOffset(it.startMs, offsetMs)) }
        }.sortedBy { it.startMs }
        val starts = shifted.map { it.startMs }
        val lines = ArrayList<LyricLine>(shifted.size)

        for ((i, entry) in shifted.withIndex()) {
            val start = entry.startMs
            val nextStart = starts.getOrNull(i + 1)?.takeIf { it > start }
            val end = if (nextStart != null && nextStart - start <= MAX_LINE_END_MS) {
                nextStart
            } else {
                start + BOUNDED_LINE_MS
            }
            val words: List<LyricWord> = when (val body = entry.body) {
                is Body.Plain -> listOf(LyricWord(body.text, start, end))
                is Body.Timed -> {
                    val list = body.parts.map { part ->
                        val pStart = part.startMs.coerceIn(start, end)
                        LyricWord(part.text, pStart, end)
                    }.toMutableList()
                    for (j in list.indices) {
                        val next = list.getOrNull(j + 1)?.startMs ?: end
                        val wordEnd = maxOf(next, list[j].startMs).coerceAtMost(end)
                        list[j] = list[j].copy(endMs = wordEnd)
                    }
                    list
                }
            }
            lines.add(LyricLine(start, end, words.joinToString(" ") { it.text }, words))
        }
        if (lines.isEmpty()) return null
        return LyricsDoc(
            sync = if (enhanced) SyncLevel.WORD else SyncLevel.LINE,
            lines = lines,
            title = metaTitle,
            artist = metaArtist,
            album = metaAlbum,
        )
    }

    /** Texte non synchronisé : une ligne par ligne non vide, horodatages factices de 4 s. */
    fun parsePlain(content: String): LyricsDoc {
        val textLines = content.trimStart('\uFEFF').lines().map { it.trim() }.filter { it.isNotEmpty() }
        val total = textLines.size
        val lines = textLines.mapIndexed { i, text ->
            val start = i * 4_000L
            val end = if (i + 1 < total) start + 4_000L else start + 8_000L
            LyricLine(start, end, text, listOf(LyricWord(text, start, end)))
        }
        return LyricsDoc(sync = SyncLevel.PLAIN, lines = lines)
    }

    private fun applyOffset(t: Long, offsetMs: Long): Long =
        if (offsetMs >= 0) t + offsetMs else maxOf(0L, t + offsetMs)

    private fun parseBody(text: String): Body =
        if (!text.contains('<')) Body.Plain(text) else parseBodyTimed(text)

    private fun parseBodyTimed(text: String): Body {
        val segments = ArrayList<Part>()
        var cursor = text
        var currentStart: Long? = null
        val buffer = StringBuilder()
        while (true) {
            val lt = cursor.indexOf('<')
            if (lt < 0) break
            val gtRel = cursor.indexOf('>', lt + 1)
            if (gtRel < 0) break
            val tag = cursor.substring(lt + 1, gtRel)
            val ts = parseTimestamp(tag)
            if (ts != null) {
                buffer.append(cursor, 0, lt)
                val trimmed = buffer.toString().trim()
                if (trimmed.isNotEmpty()) currentStart?.let { segments.add(Part(trimmed, it)) }
                buffer.setLength(0)
                currentStart = ts
                cursor = cursor.substring(gtRel + 1)
            } else {
                buffer.append(cursor, 0, gtRel + 1)
                cursor = cursor.substring(gtRel + 1)
            }
        }
        buffer.append(cursor)
        val trimmed = buffer.toString().trim()
        if (trimmed.isNotEmpty()) currentStart?.let { segments.add(Part(trimmed, it)) }
        return if (segments.isEmpty()) Body.Plain(text) else Body.Timed(segments)
    }
}
