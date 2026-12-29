package io.github.matheotaku4.overlayrics.lyrics.providers

import io.github.matheotaku4.overlayrics.lyrics.LrcParser
import io.github.matheotaku4.overlayrics.lyrics.LyricsDoc
import io.github.matheotaku4.overlayrics.lyrics.LyricsFormat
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
 * La recherche manuelle utilise `GET /api/search?q=` ; un candidat se récupère
 * par identifiant (`GET /api/get/{id}`) ou par signature.
 */
class LrclibProvider(private val http: HttpFetcher) : LyricsProvider {
    override val id: String = SOURCE_ID
    override val label: String = SOURCE_LABEL

    private data class Record(
        val id: Long?,
        val trackName: String,
        val artistName: String,
        val albumName: String,
        val durationMs: Long?,
        val instrumental: Boolean,
        val plainLyrics: String?,
        val syncedLyrics: String?,
    )

    /** Recherche automatique pour le morceau joué ; null si aucune correspondance valable. */
    override fun auto(track: TrackInfo): FetchedLyrics? {
        val title = TextMatch.cleanTitle(track.title)
        val artist = TextMatch.cleanArtist(track.artist)
        if (title.isEmpty() || artist.isEmpty()) return null
        val album = track.album.trim()
        val durationSec = durationSec(track.durationMs)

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
                    if (score.valid) return fetched(record, score.total)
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
        if (res.status != 200) throw httpError(res.status)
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
        return best?.let { fetched(it, bestTotal) }
    }

    /** Recherche manuelle : `q` ou, à défaut, titre et artiste du morceau courant. */
    override fun search(query: String, hint: TrackInfo?): List<LyricsCandidate> {
        val q = query.trim()
        val params = LinkedHashMap<String, String>()
        if (q.isNotEmpty()) {
            params["q"] = q
        } else if (hint != null) {
            val title = TextMatch.cleanTitle(hint.title)
            if (title.isEmpty()) return emptyList()
            params["track_name"] = title
            val artist = TextMatch.cleanArtist(hint.artist)
            if (artist.isNotEmpty()) params["artist_name"] = artist
        } else {
            return emptyList()
        }
        val res = http.get(buildUrl("$BASE/api/search", params))
        if (res.status == 404) return emptyList()
        if (res.status != 200) throw httpError(res.status)
        val array = JSONArray(res.body)
        val out = ArrayList<LyricsCandidate>()
        for (i in 0 until minOf(array.length(), 20)) {
            val record = array.optJSONObject(i)?.let { parseRecord(it) } ?: continue
            val score = if (hint != null) {
                TextMatch.matchScore(hint, record.trackName, record.artistName, record.durationMs).total
            } else {
                0.5f
            }
            out.add(candidate(record, score))
        }
        return out
    }

    /** Récupère un candidat par identifiant ou par signature. */
    override fun fetch(ref: FetchRef): FetchedLyrics {
        val r = ref as? FetchRef.Lrclib
            ?: throw ProviderException("LRCLIB : référence de candidat invalide")
        val record = if (r.id != null) {
            getById(r.id)
        } else {
            val track = r.track?.trim().orEmpty()
            val artist = r.artist?.trim().orEmpty()
            if (track.isEmpty() || artist.isEmpty()) {
                throw ProviderException("LRCLIB : signature de morceau incomplète")
            }
            getSignature(track, artist, r.album.orEmpty(), r.durationSec)
        }
        return fetched(record, 0.9f)
            ?: throw ProviderException("LRCLIB : aucune parole dans cet enregistrement")
    }

    private fun getById(id: Long): Record {
        val res = http.get("$BASE/api/get/$id")
        if (res.status == 404) throw ProviderException("LRCLIB : paroles introuvables")
        if (res.status != 200) throw httpError(res.status)
        return parseRecord(JSONObject(res.body))
    }

    private fun getSignature(track: String, artist: String, album: String, durationSec: Long?): Record {
        val params = LinkedHashMap<String, String>()
        params["track_name"] = track
        params["artist_name"] = artist
        if (album.isNotBlank()) params["album_name"] = album
        if (durationSec != null && durationSec in 1..3600) params["duration"] = durationSec.toString()
        val res = http.get(buildUrl("$BASE/api/get", params))
        if (res.status == 404) throw ProviderException("LRCLIB : paroles introuvables")
        if (res.status != 200) throw httpError(res.status)
        return parseRecord(JSONObject(res.body))
    }

    private fun httpError(status: Int): ProviderException = when (status) {
        429 -> ProviderException("débit limité par LRCLIB")
        in 500..599 -> ProviderException("LRCLIB indisponible (HTTP $status)")
        else -> ProviderException("LRCLIB : HTTP $status")
    }

    private fun parseRecord(obj: JSONObject): Record = Record(
        id = if (obj.has("id") && !obj.isNull("id")) obj.optLong("id") else null,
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

    private fun candidate(record: Record, score: Float): LyricsCandidate {
        val (sync, formatLabel) = syncOf(record)
        return LyricsCandidate(
            source = SOURCE_ID,
            sourceLabel = SOURCE_LABEL,
            id = record.id?.toString() ?: "${record.trackName} — ${record.artistName}",
            title = record.trackName,
            artist = record.artistName,
            album = record.albumName,
            durationMs = record.durationMs,
            sync = sync,
            formatLabel = formatLabel,
            preview = previewFromRecord(record),
            score = score,
            fetch = FetchRef.Lrclib(
                id = record.id,
                track = record.trackName.ifBlank { null },
                artist = record.artistName.ifBlank { null },
                album = record.albumName.ifBlank { null },
                durationSec = record.durationMs?.let { ((it + 500) / 1000) },
            ),
        )
    }

    private fun fetched(record: Record, score: Float): FetchedLyrics? {
        val doc = recordToDoc(record) ?: return null
        return FetchedLyrics(doc = doc, candidate = candidate(record, score))
    }

    private fun recordToDoc(record: Record): LyricsDoc? {
        record.syncedLyrics?.let { synced ->
            val parsed = LrcParser.parse(synced)
            if (parsed != null && !parsed.isEmpty) {
                val format = if (hasInlineWordTags(synced)) LyricsFormat.ENHANCED_LRC else LyricsFormat.LRC
                return stamped(parsed.copy(format = format), record)
            }
        }
        record.plainLyrics?.let { plain ->
            val parsed = LrcParser.parsePlain(plain)
            if (!parsed.isEmpty) return stamped(parsed.copy(format = LyricsFormat.PLAIN), record)
        }
        if (record.instrumental) {
            return LyricsDoc(
                sync = SyncLevel.PLAIN,
                lines = emptyList(),
                instrumentalOnly = true,
                sourceId = SOURCE_ID,
                sourceLabel = SOURCE_LABEL,
                format = LyricsFormat.PLAIN,
                title = record.trackName.ifBlank { null },
                artist = record.artistName.ifBlank { null },
                album = record.albumName.ifBlank { null },
                durationMs = record.durationMs,
            )
        }
        return null
    }

    private fun stamped(doc: LyricsDoc, record: Record): LyricsDoc = doc.copy(
        sourceId = SOURCE_ID,
        sourceLabel = SOURCE_LABEL,
        credit = null,
        title = record.trackName.ifBlank { doc.title },
        artist = record.artistName.ifBlank { doc.artist },
        album = record.albumName.ifBlank { doc.album },
        durationMs = record.durationMs ?: doc.durationMs,
    )

    private fun previewFromRecord(record: Record): String {
        record.syncedLyrics?.let { synced ->
            val lines = synced.lineSequence()
                .map { stripLrcMarkup(it) }
                .filter { it.isNotEmpty() }
                .take(3)
                .toList()
            if (lines.isNotEmpty()) return lines.joinToString("\n")
        }
        if (record.instrumental) return "(instrumental — pas de paroles)"
        record.plainLyrics?.let { plain ->
            val lines = plain.lineSequence().map { it.trim() }.filter { it.isNotEmpty() }.take(3).toList()
            if (lines.isNotEmpty()) return lines.joinToString("\n")
        }
        return ""
    }

    private fun stripLrcMarkup(line: String): String {
        var s = line.trim()
        while (s.startsWith("[")) {
            val close = s.indexOf(']', 1)
            if (close < 0) break
            val tag = s.substring(1, close)
            if (LrcParser.parseTimestamp(tag) != null || tag.contains(':')) {
                s = s.substring(close + 1).trimStart()
            } else {
                break
            }
        }
        val out = StringBuilder()
        var cursor = s
        while (true) {
            val lt = cursor.indexOf('<')
            if (lt < 0) break
            val gt = cursor.indexOf('>', lt + 1)
            if (gt < 0) break
            out.append(cursor, 0, lt)
            cursor = cursor.substring(gt + 1)
        }
        out.append(cursor)
        return out.toString().trim()
    }

    private fun durationSec(durationMs: Long?): Long? =
        durationMs?.takeIf { it > 0 }?.let { (it + 500) / 1000 }?.takeIf { it in 1..3600 }

    companion object {
        const val BASE = "https://lrclib.net"
        const val SOURCE_ID = "lrclib"
        const val SOURCE_LABEL = "LRCLIB"
    }
}
