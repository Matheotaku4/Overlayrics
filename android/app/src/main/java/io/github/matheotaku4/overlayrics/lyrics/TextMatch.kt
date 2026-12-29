package io.github.matheotaku4.overlayrics.lyrics

import io.github.matheotaku4.overlayrics.media.TrackInfo
import java.util.Locale

/** Résultat d'une comparaison entre un candidat de paroles et le morceau joué. */
data class MatchScore(
    val title: Float,
    val artist: Float,
    val duration: Float,
    val total: Float,
    val valid: Boolean,
)

enum class DurationFit { CLOSE, ACCEPTABLE, LOOSE, BAD, UNKNOWN }

/**
 * Nettoyage des métadonnées et rapprochement avec les bases de paroles.
 * Portage de `crates/core/src/clean.rs` : mêmes règles de nettoyage, de
 * similarité et de rejet (titre, artiste, durée).
 */
object TextMatch {
    private val NOISE_KEYWORDS = listOf(
        "official", "video", "vidéo", "audio", "lyric", "lyrics", "paroles",
        "visualizer", "visualiser", "music video", "clip officiel", "clip",
        "m/v", "mv", "hd", "hq", "4k", "8k", "1080p", "720p", "remaster",
        "remastered", "remasterisé", "topic", "explicit", "clean", "censored",
        "color coded", "lyric video", "full song", "full audio", "audio only",
        "mono", "stereo", "feat", "ft.", "ft ", "featuring", "with ",
    )

    private val DASH_NOISE = listOf(
        "official video", "official music video", "official audio",
        "official lyric video", "lyric video", "lyrics", "audio", "visualizer",
        "remaster", "remastered", "remastered 2011", "topic", "vevo",
        "clip officiel", "music video", "mv",
    )

    private val FEAT_MARKERS = listOf(" feat. ", " feat ", " ft. ", " ft ", " featuring ", " with ", " x ")

    /** Nettoie un titre : retire `(Official Video)`, `[Remastered]`, `feat. …`, `- Topic`. */
    fun cleanTitle(raw: String): String {
        var s = raw.trim()
        while (true) {
            val before = s
            s = removeNoiseBrackets(s, '(', ')')
            s = removeNoiseBrackets(s, '[', ']')
            s = removeNoiseBrackets(s, '（', '）')
            if (s == before) break
        }
        s = stripTrailingFeat(s)
        s = stripDashNoise(s)
        for (suffix in listOf(" - Topic", " - topic", "- Topic", "VEVO")) {
            if (s.endsWith(suffix)) s = s.dropLast(suffix.length).trim()
        }
        s = collapseWs(s)
        s = s.trim { it.isWhitespace() || it in "-–—|:,." }
        return collapseWs(s)
    }

    /** Nettoie un nom d'artiste : `Artist - Topic` devient `Artist`. */
    fun cleanArtist(raw: String): String {
        var s = raw.trim()
        for (suffix in listOf(" - Topic", " - topic", "- Topic", " - VEVO", " VEVO", "VEVO")) {
            if (s.endsWith(suffix)) s = s.dropLast(suffix.length).trim()
        }
        return collapseWs(s)
    }

    fun collapseWs(s: String): String = s.split(Regex("\\s+")).filter { it.isNotEmpty() }.joinToString(" ")

    /** Forme de comparaison : minuscules, sans ponctuation ni accents latins. */
    fun normalize(s: String): String {
        val lower = s.lowercase()
        val out = StringBuilder(lower.length)
        var lastSpace = true
        for (ch in lower) {
            val mapped = deaccent(ch)
            if (mapped.isLetterOrDigit()) {
                out.append(mapped.lowercaseChar())
                lastSpace = false
            } else if (!lastSpace) {
                out.append(' ')
                lastSpace = true
            }
        }
        return out.toString().trim()
    }

    private fun deaccent(ch: Char): Char = when (ch) {
        'à', 'á', 'â', 'ã', 'ä', 'å', 'ā' -> 'a'
        'ç' -> 'c'
        'è', 'é', 'ê', 'ë', 'ē' -> 'e'
        'ì', 'í', 'î', 'ï', 'ī' -> 'i'
        'ñ' -> 'n'
        'ò', 'ó', 'ô', 'õ', 'ö', 'ø', 'ō' -> 'o'
        'ù', 'ú', 'û', 'ü', 'ū' -> 'u'
        'ý', 'ÿ' -> 'y'
        'ł' -> 'l'
        'œ' -> 'o'
        'æ' -> 'a'
        else -> ch
    }

    /** Similarité entre deux textes dans [0, 1] (coefficient de Dice par jetons). */
    fun textSimilarity(a: String, b: String): Float {
        val na = normalize(a)
        val nb = normalize(b)
        if (na.isEmpty() || nb.isEmpty()) return 0f
        if (na == nb) return 1f
        if (na.startsWith(nb) || nb.startsWith(na) || na.contains(nb) || nb.contains(na)) {
            val ratio = minOf(na.length, nb.length).toFloat() / maxOf(na.length, nb.length).toFloat()
            if (ratio > 0.6f) return 0.95f
        }
        val ta = na.split(' ').filter { it.isNotEmpty() }
        val tb = nb.split(' ').filter { it.isNotEmpty() }
        if (ta.isEmpty() || tb.isEmpty()) return 0f
        var inter = 0
        val used = BooleanArray(tb.size)
        for (x in ta) {
            val pos = tb.indices.firstOrNull { !used[it] && tb[it] == x }
            if (pos != null) {
                used[pos] = true
                inter++
            }
        }
        return 2f * inter / (ta.size + tb.size).toFloat()
    }

    /** Similarité entre deux crédits d'artistes (listes, `feat.`, `&`). */
    fun artistSimilarity(a: String, b: String): Float {
        val partsA = splitArtists(a)
        val partsB = splitArtists(b)
        if (partsA.isEmpty() || partsB.isEmpty()) return 0f
        val na = partsA.joinToString(" ")
        val nb = partsB.joinToString(" ")
        if (na == nb) return 1f
        var best = textSimilarity(na, nb)
        for (pa in partsA) {
            for (pb in partsB) {
                val sim = if (pa == pb) 1f else textSimilarity(pa, pb)
                if (sim > best) best = sim
            }
        }
        val tokensA = na.split(' ').filter { it.isNotEmpty() }
        val tokensB = nb.split(' ').filter { it.isNotEmpty() }
        val shared = tokensA.count { it in tokensB }
        val tokenScore = shared.toFloat() / maxOf(tokensA.size, tokensB.size, 1).toFloat()
        return maxOf(best, tokenScore * 0.9f)
    }

    private fun splitArtists(raw: String): List<String> {
        var base = cleanArtist(raw).lowercase()
        for (marker in listOf(" feat. ", " feat ", " ft. ", " ft ", " featuring ", " with ")) {
            val pos = base.indexOf(marker)
            if (pos >= 0) base = base.substring(0, pos)
        }
        val out = ArrayList<String>()
        for (chunk in base.split(',', '&', '/', ';', '|')) {
            for (sub in chunk.split(" x ")) {
                val n = normalize(sub)
                if (n.isNotEmpty() && n !in out) out.add(n)
            }
        }
        return out
    }

    fun durationFit(aMs: Long?, bMs: Long?): DurationFit {
        if (aMs == null || bMs == null || bMs <= 0) return DurationFit.UNKNOWN
        val diff = kotlin.math.abs(aMs - bMs)
        return when {
            diff <= 2_000 -> DurationFit.CLOSE
            diff <= 5_000 -> DurationFit.ACCEPTABLE
            diff <= 10_000 -> DurationFit.LOOSE
            else -> DurationFit.BAD
        }
    }

    /** Score un candidat ; rejeté si le titre, l'artiste ou la durée ne collent pas. */
    fun matchScore(track: TrackInfo, title: String, artist: String, durationMs: Long?): MatchScore {
        val titleSim = textSimilarity(cleanTitle(title), cleanTitle(track.title))
        val artistSim = artistSimilarity(artist, track.artist)
        val fit = durationFit(track.durationMs, durationMs)
        val durationScore = when (fit) {
            DurationFit.CLOSE -> 1f
            DurationFit.ACCEPTABLE -> 0.75f
            DurationFit.LOOSE -> 0.35f
            DurationFit.BAD -> 0f
            DurationFit.UNKNOWN -> 0.6f
        }
        val durationOk = fit != DurationFit.BAD
        val artistOk = track.artist.isBlank() || artist.isBlank() || artistSim >= 0.34f
        val titleOk = titleSim >= 0.6f
        val valid = titleOk && artistOk && durationOk
        val total = 0.45f * titleSim + 0.25f * artistSim + 0.30f * durationScore
        return MatchScore(titleSim, artistSim, durationScore, total, valid)
    }

    /** Clé stable de morceau pour le cache disque (nom de fichier sûr). */
    fun trackKey(track: TrackInfo): String {
        val title = normalize(cleanTitle(track.title))
        val artist = normalize(cleanArtist(track.artist))
        val album = normalize(track.album)
        val bucket = (track.durationMs ?: 0L) / 2000L
        val hash = fnv1a64("$title|$artist|$album|$bucket")
        var slug = title.filter { it in 'a'..'z' || it in '0'..'9' }.take(28)
        if (slug.isEmpty()) slug = "track"
        val artistSlug = artist.filter { it in 'a'..'z' || it in '0'..'9' }.take(14)
        val hex = String.format(Locale.ROOT, "%016x", hash)
        return if (artistSlug.isEmpty()) "$slug-$hex" else "$slug-$artistSlug-$hex"
    }

    /** Clé de mémorisation d'un décalage par morceau (sans durée ni album). */
    fun offsetKey(track: TrackInfo): String =
        normalize(cleanTitle(track.title)) + "|" + normalize(cleanArtist(track.artist))

    fun fnv1a64(text: String): Long {
        var hash = -3750763034362895579L // 0xcbf29ce484222325
        for (byte in text.toByteArray(Charsets.UTF_8)) {
            hash = hash xor (byte.toLong() and 0xffL)
            hash *= 1099511628211L // 0x100000001b3
        }
        return hash
    }

    private fun removeNoiseBrackets(s: String, open: Char, close: Char): String {
        val out = StringBuilder(s.length)
        var rest = s
        while (true) {
            val start = rest.indexOf(open)
            if (start < 0) {
                out.append(rest)
                break
            }
            val after = rest.substring(start + 1)
            val relEnd = after.indexOf(close)
            if (relEnd < 0) {
                out.append(rest)
                break
            }
            val inner = after.substring(0, relEnd)
            val end = start + 1 + relEnd + 1
            val lower = inner.lowercase()
            val isNoise = NOISE_KEYWORDS.any { lower.contains(it) }
            out.append(rest, 0, start)
            if (!isNoise) out.append(rest, start, end)
            rest = rest.substring(end)
        }
        return out.toString()
    }

    private fun stripTrailingFeat(s: String): String {
        val lower = s.lowercase()
        var best: Int? = null
        for (marker in FEAT_MARKERS) {
            val pos = lower.lastIndexOf(marker)
            if (pos > lower.length / 3) {
                best = best?.let { minOf(it, pos) } ?: pos
            }
        }
        return if (best != null) s.substring(0, best).trim() else s
    }

    private fun stripDashNoise(s: String): String {
        val lower = s.lowercase()
        var cut: Int? = null
        for (sep in listOf(" - ", " – ", " — ", " | ")) {
            val pos = lower.lastIndexOf(sep)
            if (pos < 0) continue
            val tail = lower.substring(pos + sep.length).trim()
            val noisy = DASH_NOISE.any { n ->
                tail == n || tail.startsWith("$n ") || tail.startsWith("$n 20")
            }
            if (noisy) cut = cut?.let { minOf(it, pos) } ?: pos
        }
        return if (cut != null) s.substring(0, cut).trim() else s
    }
}
