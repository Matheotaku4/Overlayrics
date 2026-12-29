package io.github.matheotaku4.overlayrics.lyrics.providers

import io.github.matheotaku4.overlayrics.lyrics.LyricsDoc
import io.github.matheotaku4.overlayrics.lyrics.LyricsFormat
import io.github.matheotaku4.overlayrics.lyrics.LyricLine
import io.github.matheotaku4.overlayrics.lyrics.LyricPart
import io.github.matheotaku4.overlayrics.lyrics.LyricWord
import io.github.matheotaku4.overlayrics.lyrics.ProviderException
import io.github.matheotaku4.overlayrics.lyrics.SourceCredit
import io.github.matheotaku4.overlayrics.lyrics.SyncLevel
import io.github.matheotaku4.overlayrics.lyrics.TextMatch
import io.github.matheotaku4.overlayrics.media.TrackInfo
import io.github.matheotaku4.overlayrics.util.HttpFetcher
import io.github.matheotaku4.overlayrics.util.buildUrl
import java.util.concurrent.atomic.AtomicInteger
import kotlin.math.roundToLong
import org.json.JSONArray
import org.json.JSONObject

/**
 * YouLyPlus : backend ouvert LyricsPlus (API KPoe), agrégateur de paroles
 * synchronisées. `GET /v2/lyrics/get?title=&artist=&album=&duration=` renvoie
 * une chronologie JSON (`lyrics[]` avec temps de ligne et `syllabus[]` de
 * jetons datés mot ou syllabe). Plusieurs miroirs communautaires sont essayés
 * à tour de rôle ; le dernier miroir qui a répondu est retenté en premier.
 */
class LyricsPlusProvider(private val http: HttpFetcher) : LyricsProvider {
    override val id: String = SOURCE_ID
    override val label: String = SOURCE_LABEL

    override fun auto(track: TrackInfo): FetchedLyrics? {
        val song = TextMatch.cleanTitle(track.title)
        val artist = TextMatch.cleanArtist(track.artist)
        if (song.isEmpty() || artist.isEmpty()) return null
        val d = durationSec(track.durationMs)
        return try {
            fetchLyrics(song, artist, track.album.trim(), d)
        } catch (e: ProviderException) {
            if (e.message == NOT_FOUND) null else throw e
        }
    }

    override fun search(query: String, hint: TrackInfo?): List<LyricsCandidate> {
        val q = query.trim()
        if (q.isEmpty()) return emptyList()
        val body = requestJson("/v1/songlist/search", mapOf("q" to q)) ?: return emptyList()
        val results = body.optJSONArray("results") ?: return emptyList()
        val out = ArrayList<LyricsCandidate>()
        for (i in 0 until minOf(results.length(), 12)) {
            val item = results.optJSONObject(i) ?: continue
            searchHitToCandidate(item, hint)?.let { out.add(it) }
        }
        return out
    }

    override fun fetch(ref: FetchRef): FetchedLyrics {
        val r = ref as? FetchRef.YouLyPlus
            ?: throw ProviderException("YouLyPlus : référence de candidat invalide")
        return fetchLyrics(r.title, r.artist, r.album, r.durationSec)
    }

    private fun searchHitToCandidate(item: JSONObject, hint: TrackInfo?): LyricsCandidate? {
        val title = item.str("title").trim()
        val artist = item.str("artist").trim()
        if (title.isEmpty() || artist.isEmpty()) return null
        val album = item.str("album").trim()
        val durationMs = if (item.has("durationMs") && !item.isNull("durationMs")) {
            item.optLong("durationMs").takeIf { it > 0 }
        } else {
            null
        }
        val dbId = itemId(item.opt("id"))
        val isrc = item.str("isrc").trim()
        val id = if (isrc.isEmpty()) {
            dbId?.takeIf { it.isNotEmpty() } ?: "$title — $artist"
        } else {
            isrc
        }
        val preview = if (isrc.isEmpty()) "" else "ISRC $isrc"
        val score = if (hint != null) {
            TextMatch.matchScore(hint, title, artist, durationMs).total * 0.5f
        } else {
            0.5f
        }
        return LyricsCandidate(
            source = SOURCE_ID,
            sourceLabel = SOURCE_LABEL,
            id = id,
            title = title,
            artist = artist,
            album = album,
            durationMs = durationMs,
            sync = SyncLevel.WORD,
            formatLabel = LyricsFormat.KPOE.label,
            preview = preview,
            score = score,
            fetch = FetchRef.YouLyPlus(
                title = title,
                artist = artist,
                album = album,
                durationSec = durationMs?.let { (it + 500) / 1000 } ?: 0,
            ),
        )
    }

    /** Identifiant exploitable de l'objet `id` du backend (`{"db":"1187"}`, …). */
    private fun itemId(id: Any?): String? {
        val obj = id as? JSONObject ?: return null
        val value: Any? = if (obj.has("db") && !obj.isNull("db")) obj.opt("db") else obj.keys().asSequence().firstOrNull()?.let { obj.opt(it) }
        return when (value) {
            is String -> value.trim().takeIf { it.isNotEmpty() }
            is Number -> value.toString()
            else -> null
        }
    }

    /**
     * GET JSON sur les miroirs LyricsPlus. Le dernier miroir qui a répondu est
     * essayé en premier ; un miroir injoignable ou qui renvoie une page non JSON
     * passe la main au suivant. Un `404` JSON d'un miroir valide signifie
     * « introuvable » (null) et arrête là.
     */
    private fun requestJson(path: String, query: Map<String, String>): JSONObject? {
        val start = GOOD_HOST.get() % HOSTS.size
        var lastErr: String? = null
        for (offset in 0 until HOSTS.size) {
            val idx = (start + offset) % HOSTS.size
            val url = buildUrl(HOSTS[idx] + path, query)
            val res = try {
                http.get(url)
            } catch (_: Exception) {
                lastErr = "YouLyPlus : erreur réseau"
                continue
            }
            if (res.status in 200..299) {
                try {
                    val obj = JSONObject(res.body)
                    GOOD_HOST.set(idx)
                    return obj
                } catch (_: Exception) {
                    lastErr = "YouLyPlus : réponse illisible"
                    continue
                }
            }
            if (res.status == 404) {
                if (res.body.trimStart().startsWith("{")) return null
                lastErr = "YouLyPlus : HTTP 404"
                continue
            }
            lastErr = when (res.status) {
                429 -> "débit limité par YouLyPlus"
                503 -> "YouLyPlus indisponible (HTTP 503)"
                else -> "YouLyPlus : HTTP ${res.status}"
            }
        }
        throw ProviderException(lastErr ?: NOT_FOUND)
    }

    private fun fetchLyrics(title: String, artist: String, album: String, durationSec: Long): FetchedLyrics {
        val t = title.trim()
        val a = artist.trim()
        val al = album.trim()
        if (t.isEmpty() || a.isEmpty()) throw ProviderException(NOT_FOUND)
        val params = LinkedHashMap<String, String>()
        params["title"] = t
        params["artist"] = a
        if (al.isNotEmpty()) params["album"] = al
        if (durationSec in 1..3600) params["duration"] = durationSec.toString()
        val body = requestJson("/v2/lyrics/get", params) ?: throw ProviderException(NOT_FOUND)
        var doc = buildDoc(body) ?: throw ProviderException(NOT_FOUND)
        val outTitle = doc.title?.takeIf { it.isNotEmpty() } ?: t
        val outArtist = doc.artist?.takeIf { it.isNotEmpty() } ?: a
        val outAlbum = doc.album ?: al
        if (doc.title.isNullOrEmpty()) doc = doc.copy(title = outTitle)
        if (doc.artist.isNullOrEmpty()) doc = doc.copy(artist = outArtist)
        if (doc.album.isNullOrEmpty() && outAlbum.isNotEmpty()) doc = doc.copy(album = outAlbum)
        if (doc.durationMs == null && durationSec in 1..3600) doc = doc.copy(durationMs = durationSec * 1000)
        val durationMs = doc.durationMs
        val candidate = LyricsCandidate(
            source = SOURCE_ID,
            sourceLabel = SOURCE_LABEL,
            id = "$outTitle — $outArtist",
            title = outTitle,
            artist = outArtist,
            album = outAlbum,
            durationMs = durationMs,
            sync = doc.sync,
            formatLabel = doc.format.label,
            preview = doc.preview(3),
            score = 0.9f,
            fetch = FetchRef.YouLyPlus(outTitle, outArtist, outAlbum, durationSec),
        )
        return FetchedLyrics(doc, candidate)
    }

    /** Construit un document depuis une charge KPoe v2 ; null si aucune parole. */
    internal fun buildDoc(body: JSONObject): LyricsDoc? {
        if (body.str("type").equals("none", ignoreCase = true)) return null
        val metadata = body.optJSONObject("metadata") ?: JSONObject()
        val lyrics = body.optJSONArray("lyrics") ?: JSONArray()
        val lines = ArrayList<LyricLine>()
        for (i in 0 until lyrics.length()) {
            val raw = lyrics.optJSONObject(i) ?: continue
            val start = raw.optLong("time", 0).coerceAtLeast(0)
            val dur = raw.optLong("duration", 0).coerceAtLeast(0)
            val end = start + dur
            val syllabus = raw.optJSONArray("syllabus")
            var words: List<LyricWord>
            var background: List<LyricWord>
            if (syllabus == null || syllabus.length() == 0) {
                val text = raw.str("text").trim()
                if (text.isEmpty()) continue
                words = listOf(LyricWord(text, start, maxOf(end, start + 800)))
                background = emptyList()
            } else {
                val pair = wordsFromSyllabus(syllabus, start)
                words = pair.first
                background = pair.second
            }
            if (words.isEmpty() && background.isEmpty()) continue
            val text = if (raw.str("text").trim().isEmpty()) {
                words.joinToString(" ") { it.text }
            } else {
                raw.str("text").trim()
            }
            val agent = raw.optJSONObject("element")?.str("singer")?.trim()?.takeIf { it.isNotEmpty() }
            val agents = metadata.optJSONObject("agents")
            val singer = agent?.let { agents?.optJSONObject(it)?.str("name")?.trim()?.takeIf { s -> s.isNotEmpty() } }
            lines.add(
                LyricLine(
                    startMs = start,
                    endMs = end,
                    text = text,
                    words = words,
                    background = background,
                    agent = agent,
                    singer = singer,
                ),
            )
        }
        if (lines.isEmpty()) return null
        lines.sortBy { it.startMs }
        // Une ligne sans durée exploitable dure jusqu'à la suivante (ou 4 s).
        for (i in lines.indices) {
            if (lines[i].endMs <= lines[i].startMs) {
                val next = lines.getOrNull(i + 1)?.startMs?.takeIf { it > lines[i].startMs }
                lines[i] = lines[i].copy(endMs = next ?: (lines[i].startMs + 4000))
            }
        }
        val sync = if (lines.any { l -> (l.words + l.background).any { it.hasParts() } }) {
            SyncLevel.WORD
        } else {
            SyncLevel.LINE
        }
        val title = metadata.str("title").trim()
        val artist = metadata.str("artist").trim()
        val album = metadata.str("album").trim()
        val totalDuration = optDoubleOrString(metadata, "totalDuration")
        val language = metadata.str("language").trim()
        return LyricsDoc(
            sync = sync,
            lines = lines,
            sourceId = SOURCE_ID,
            sourceLabel = SOURCE_LABEL,
            format = LyricsFormat.KPOE,
            credit = SourceCredit(service = "YouLyPlus", url = WEB_URL),
            title = title.takeIf { it.isNotEmpty() },
            artist = artist.takeIf { it.isNotEmpty() },
            album = album.takeIf { it.isNotEmpty() },
            durationMs = totalDuration?.takeIf { it > 0.0 }?.let { (it * 1000.0).roundToLong() },
            language = language.takeIf { it.isNotEmpty() },
        )
    }

    private fun optDoubleOrString(obj: JSONObject, key: String): Double? {
        if (!obj.has(key) || obj.isNull(key)) return null
        val raw = obj.opt(key)
        return when (raw) {
            is Number -> raw.toDouble()
            is String -> raw.trim().toDoubleOrNull()
            else -> null
        }
    }

    /**
     * Convertit `syllabus[]` en mots. Des jetons coupés dans un mot
     * (`be` + `fore`) fusionnent en un mot à plusieurs fragments datés ; un
     * jeton contenant des espaces (`you were `) est découpé en plusieurs mots
     * dont la durée est partagée au nombre de caractères. Les jetons de chœurs
     * (`isBackground`) vont dans la seconde liste.
     */
    internal fun wordsFromSyllabus(tokens: JSONArray, lineStart: Long): Pair<List<LyricWord>, List<LyricWord>> {
        val mainWords = ArrayList<LyricWord>()
        val bgWords = ArrayList<LyricWord>()
        var cur = ArrayList<LyricPart>()
        var curBg = false

        fun flush() {
            if (cur.isEmpty()) return
            val parts = cur
            cur = ArrayList()
            val text = parts.joinToString("") { it.text }
            val start = parts.minOf { it.startMs }
            val end = parts.maxOf { it.endMs }.coerceAtLeast(start)
            val word = LyricWord(text, start, end, parts)
            if (curBg) bgWords.add(word) else mainWords.add(word)
        }

        for (i in 0 until tokens.length()) {
            val tok = tokens.optJSONObject(i) ?: continue
            val raw = tok.str("text")
            val trimmed = raw.trim()
            val isBg = tok.optBoolean("isBackground", false)
            if (trimmed.isEmpty()) {
                flush()
                curBg = isBg
                continue
            }
            if (raw.isNotEmpty() && raw[0].isWhitespace() || isBg != curBg) {
                flush()
                curBg = isBg
            }
            val pieces = trimmed.split(Regex("\\s+")).filter { it.isNotEmpty() }
            val chars = pieces.sumOf { it.length }.coerceAtLeast(1)
            val start = tok.optLong("time", 0).coerceAtLeast(0).coerceAtLeast(lineStart)
            val end = (start + tok.optLong("duration", 0).coerceAtLeast(0)).coerceAtLeast(start + 1)
            val totalMs = (end - start).coerceAtLeast(1)
            var acc = 0
            for ((j, piece) in pieces.withIndex()) {
                if (j > 0) flush()
                val len = piece.length.coerceAtLeast(1)
                val pStart = start + totalMs * acc / chars
                acc += len
                val pEnd = start + totalMs * acc / chars
                cur.add(LyricPart(piece, pStart, pEnd.coerceAtLeast(pStart)))
            }
            if (raw.isNotEmpty() && raw[raw.length - 1].isWhitespace()) flush()
        }
        flush()
        return mainWords to bgWords
    }

    private fun durationSec(durationMs: Long?): Long =
        durationMs?.takeIf { it > 0 }?.let { (it + 500) / 1000 } ?: 0

    companion object {
        const val SOURCE_ID = "youlyplus"
        const val SOURCE_LABEL = "YouLyPlus"
        const val WEB_URL = "https://github.com/ibratabian17/LyricsPlus"
        private const val NOT_FOUND = "YouLyPlus : paroles introuvables"

        /** Miroirs publics du backend LyricsPlus, essayés dans l'ordre. */
        val HOSTS = listOf(
            "https://lyricsplus.binimum.org",
            "https://lyricsplus.prjktla.my.id",
            "https://lyricsplus.prjktla.workers.dev",
            "https://lyricsplus.atomix.one",
            "https://lyricsplus-seven.vercel.app",
            "https://lyrics-plus-backend.vercel.app",
        )

        private val GOOD_HOST = AtomicInteger(0)
    }
}
