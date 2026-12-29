package io.github.matheotaku4.overlayrics.lyrics.providers

import io.github.matheotaku4.overlayrics.lyrics.LyricsDoc
import io.github.matheotaku4.overlayrics.lyrics.LyricsFormat
import io.github.matheotaku4.overlayrics.lyrics.ProviderException
import io.github.matheotaku4.overlayrics.lyrics.SyncLevel
import io.github.matheotaku4.overlayrics.lyrics.TextMatch
import io.github.matheotaku4.overlayrics.lyrics.TtmlParser
import io.github.matheotaku4.overlayrics.media.TrackInfo
import io.github.matheotaku4.overlayrics.util.HttpFetcher
import io.github.matheotaku4.overlayrics.util.buildUrl
import org.json.JSONObject

/**
 * Better Lyrics API (<https://api.betterlyrics.org>).
 *
 * `GET /getLyrics?s=&a=&al=&d=` renvoie un TTML mis en cache, sans clé. Une
 * recherche non mise en cache exige l'en-tête `X-API-Key` ; un `401` remonte
 * une erreur claire et laisse passer aux autres sources. L'API n'a pas de
 * recherche libre : le choix manuel ne propose que le morceau courant.
 */
class BetterLyricsProvider(
    private val http: HttpFetcher,
    private val apiKey: String = "",
) : LyricsProvider {
    override val id: String = SOURCE_ID
    override val label: String = SOURCE_LABEL

    override fun auto(track: TrackInfo): FetchedLyrics? {
        val song = TextMatch.cleanTitle(track.title)
        val artist = TextMatch.cleanArtist(track.artist)
        if (song.isEmpty() || artist.isEmpty()) return null
        val album = track.album.trim()
        val d = durationSec(track.durationMs)
        return fetchLyrics(song, artist, album, d)
    }

    override fun search(query: String, hint: TrackInfo?): List<LyricsCandidate> {
        val track = hint ?: return emptyList()
        val song = TextMatch.cleanTitle(track.title)
        val artist = TextMatch.cleanArtist(track.artist)
        if (song.isEmpty() || artist.isEmpty()) return emptyList()
        val q = TextMatch.normalize(query)
        val nTitle = TextMatch.normalize(song)
        val nArtist = TextMatch.normalize(artist)
        val matches = q.isEmpty() ||
            nTitle.contains(q) || q.contains(nTitle) ||
            nArtist.contains(q) ||
            q.split(' ').any { tok -> tok.length >= 2 && (nTitle.contains(tok) || nArtist.contains(tok)) }
        if (!matches) return emptyList()
        val d = durationSec(track.durationMs)
        val album = track.album.trim()
        return listOf(
            LyricsCandidate(
                source = SOURCE_ID,
                sourceLabel = SOURCE_LABEL,
                id = "$song — $artist",
                title = song,
                artist = artist,
                album = album,
                durationMs = if (d > 0) d * 1000 else null,
                sync = SyncLevel.SYLLABLE,
                formatLabel = FORMAT_LABEL,
                preview = "(aperçu disponible à la sélection)",
                score = 1.0f,
                fetch = FetchRef.BetterLyrics(song, artist, album, d),
            ),
        )
    }

    override fun fetch(ref: FetchRef): FetchedLyrics {
        val r = ref as? FetchRef.BetterLyrics
            ?: throw ProviderException("Better Lyrics : référence de candidat invalide")
        return fetchLyrics(r.song, r.artist, r.album, r.durationSec)
    }

    private fun fetchLyrics(song: String, artist: String, album: String, durationSec: Long): FetchedLyrics {
        val params = LinkedHashMap<String, String>()
        params["s"] = song
        params["a"] = artist
        params["al"] = album
        params["d"] = durationSec.toString()
        val headers = if (apiKey.isNotBlank()) mapOf("X-API-Key" to apiKey) else emptyMap()
        val res = http.get(buildUrl("$BASE/getLyrics", params), headers)
        when {
            res.status == 401 -> throw ProviderException("Better Lyrics : clé API requise ou invalide")
            res.status == 429 -> throw ProviderException("débit limité par Better Lyrics")
            res.status == 404 -> throw ProviderException("Better Lyrics : paroles introuvables")
            res.status in 500..599 -> throw ProviderException("Better Lyrics indisponible (HTTP ${res.status})")
            res.status != 200 -> throw ProviderException("Better Lyrics : HTTP ${res.status}")
        }
        val body = try {
            JSONObject(res.body)
        } catch (_: Exception) {
            throw ProviderException("Better Lyrics : réponse illisible")
        }
        val ttml = body.str("ttml")
        if (ttml.isBlank()) throw ProviderException("Better Lyrics : réponse sans paroles")
        val parsed = try {
            TtmlParser.parse(ttml)
        } catch (_: Exception) {
            null
        } ?: throw ProviderException("Better Lyrics : TTML illisible")
        val durationMs = if (durationSec > 0) durationSec * 1000 else null
        val doc = parsed.copy(
            format = LyricsFormat.TTML,
            sourceId = SOURCE_ID,
            sourceLabel = SOURCE_LABEL,
            credit = null,
            title = song,
            artist = artist,
            album = album.ifEmpty { null },
            durationMs = durationMs,
        )
        val score = body.positiveDouble("score")?.toFloat() ?: 0.9f
        val candidate = LyricsCandidate(
            source = SOURCE_ID,
            sourceLabel = SOURCE_LABEL,
            id = "$song — $artist",
            title = song,
            artist = artist,
            album = album,
            durationMs = durationMs,
            sync = doc.sync,
            formatLabel = FORMAT_LABEL,
            preview = doc.preview(3),
            score = score,
            fetch = FetchRef.BetterLyrics(song, artist, album, durationSec),
        )
        return FetchedLyrics(doc, candidate)
    }

    private fun durationSec(durationMs: Long?): Long =
        durationMs?.takeIf { it > 0 }?.let { (it + 500) / 1000 } ?: 0

    companion object {
        const val BASE = "https://api.betterlyrics.org"
        const val SOURCE_ID = "betterlyrics"
        const val SOURCE_LABEL = "Better Lyrics API"
        const val FORMAT_LABEL = "TTML"
    }
}
