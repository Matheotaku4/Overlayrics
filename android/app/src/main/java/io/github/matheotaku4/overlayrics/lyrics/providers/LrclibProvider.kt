package io.github.matheotaku4.overlayrics.lyrics.providers

import io.github.matheotaku4.overlayrics.lyrics.LrcParser
import io.github.matheotaku4.overlayrics.lyrics.LyricsDoc
import io.github.matheotaku4.overlayrics.lyrics.ProviderException
import io.github.matheotaku4.overlayrics.lyrics.SyncLevel
import io.github.matheotaku4.overlayrics.lyrics.TextMatch
import io.github.matheotaku4.overlayrics.media.TrackInfo
import io.github.matheotaku4.overlayrics.util.HttpFetcher
import io.github.matheotaku4.overlayrics.util.buildUrl
import kotlin.math.roundToLong
import org.json.JSONArray
import org.json.JSONObject

/**
 * Fournisseur LRCLIB (<https://lrclib.net>), sans clé.
 * `GET /api/get` par signature exacte, puis repli sur `GET /api/search` avec
 * score de correspondance (titre, artiste, durée) et préférence mot > ligne.
 */
class LrclibProvider(private val http: HttpFetcher) {

    private data class Record(
        val trackName: String,
        val artistName: String,
        val albumName: String,
        val durationMs: Long?,
        val instrumental: Boolean,
        val plainLyrics: String?,
        val syncedLyrics: String?,
    )

    /** Recherche automatique pour le morceau joué ; null si aucune correspondance valable. */
    fun auto(track: TrackInfo): LyricsDoc? {
        val title = TextMatch.cleanTitle(track.title)
        val artist = TextMatch.cleanArtist(track.artist)
        if (title.isEmpty() || artist.isEmpty()) return null
        val album = track.album.trim()
        val durationSec = track.durationMs?.takeIf { it > 0 }
            ?.let { (it / 1000.0).roundToLong() }
            ?.takeIf { it in 1..3600 }

        if (durationSec != null) {
            val params = LinkedHashMap<String, String>()
            params["track_name"] = title
            params["artist_name"] = artist
            if (album.isNotEmpty()) params["album_name"] = album
            params["duration"] = durationSec.toString()
            val res = http.get(buildUrl("$BASE/api/get", params))
            when {
                res.status == 200 -> {
                    val record = parseRecord(JSONObject(res.body))
                    val score = TextMatch.matchScore(track, record.trackName, record.artistName, record.durationMs)
                    if (score.valid) return fetched(record)
                    // Enregistrement non conforme (mauvais artiste, durée trop loin) :
                    // on retombe sur la recherche.
                }
                res.status == 429 -> throw ProviderException("débit limité par LRCLIB")
                res.status >= 500 -> throw ProviderException("LRCLIB indisponible (HTTP ${res.status})")
                res.status == 404 || res.status == 400 -> Unit
                else -> throw ProviderException("LRCLIB : HTTP ${res.status}")
            }
        }

        val searchParams = LinkedHashMap<String, String>()
        searchParams["track_name"] = title
        searchParams["artist_name"] = artist
        if (album.isNotEmpty()) searchParams["album_name"] = album
        val res = http.get(buildUrl("$BASE/api/search", searchParams))
        if (res.status == 404) return null
        if (res.status != 200) throw ProviderException("LRCLIB : HTTP ${res.status}")
        val array = JSONArray(res.body)
        var best: Record? = null
        var bestTotal = -1f
        var bestSync = -1
        for (i in 0 until minOf(array.length(), 20)) {
            val record = array.optJSONObject(i)?.let { parseRecord(it) } ?: continue
            val score = TextMatch.matchScore(track, record.trackName, record.artistName, record.durationMs)
            if (!score.valid) continue
            val syncRank = syncOf(record).first.rank
            if (best == null || score.total > bestTotal || (score.total == bestTotal && syncRank > bestSync)) {
                best = record
                bestTotal = score.total
                bestSync = syncRank
            }
        }
        return best?.let { fetched(it) }
    }

    private fun parseRecord(obj: JSONObject): Record = Record(
        trackName = obj.str("trackName"),
        artistName = obj.str("artistName"),
        albumName = obj.str("albumName"),
        durationMs = obj.positiveDouble("duration")?.let { (it * 1000.0).roundToLong() },
        instrumental = obj.optBoolean("instrumental", false),
        plainLyrics = obj.str("plainLyrics").takeIf { it.isNotBlank() },
        syncedLyrics = obj.str("syncedLyrics").takeIf { it.isNotBlank() },
    )

    private fun syncOf(record: Record): Pair<SyncLevel, String> {
        record.syncedLyrics?.let { synced ->
            return if (hasInlineWordTags(synced)) {
                SyncLevel.WORD to "LRC enrichi"
            } else {
                SyncLevel.LINE to "LRC"
            }
        }
        if (record.plainLyrics != null) return SyncLevel.PLAIN to "Texte"
        return SyncLevel.PLAIN to "Instrumental"
    }

    private fun hasInlineWordTags(text: String): Boolean {
        var rest = text
        while (true) {
            val lt = rest.indexOf('<')
            if (lt < 0) return false
            val after = rest.substring(lt + 1)
            val gt = after.indexOf('>')
            if (gt < 0) return false
            if (LrcParser.parseTimestamp(after.substring(0, gt)) != null) return true
            rest = after.substring(gt + 1)
        }
    }

    private fun fetched(record: Record): LyricsDoc? {
        val doc = recordToDoc(record) ?: return null
        return doc.copy(
            sourceId = SOURCE_ID,
            sourceLabel = SOURCE_LABEL,
            credit = null,
            title = record.trackName.takeIf { it.isNotBlank() } ?: doc.title,
            artist = record.artistName.takeIf { it.isNotBlank() } ?: doc.artist,
            album = record.albumName.takeIf { it.isNotBlank() } ?: doc.album,
            durationMs = record.durationMs ?: doc.durationMs,
        )
    }

    private fun recordToDoc(record: Record): LyricsDoc? {
        record.syncedLyrics?.let { synced ->
            val parsed = LrcParser.parse(synced)
            if (parsed != null && !parsed.isEmpty) return parsed
        }
        record.plainLyrics?.let { plain ->
            val parsed = LrcParser.parsePlain(plain)
            if (!parsed.isEmpty) return parsed
        }
        if (record.instrumental) {
            return LyricsDoc(sync = SyncLevel.PLAIN, lines = emptyList(), instrumentalOnly = true)
        }
        return null
    }

    companion object {
        const val BASE = "https://lrclib.net"
        const val SOURCE_ID = "lrclib"
        const val SOURCE_LABEL = "LRCLIB"
    }
}
