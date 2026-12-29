package io.github.matheotaku4.overlayrics.data

import io.github.matheotaku4.overlayrics.lyrics.TextMatch
import io.github.matheotaku4.overlayrics.media.TrackInfo
import io.github.matheotaku4.overlayrics.util.BinaryFetcher
import io.github.matheotaku4.overlayrics.util.HttpFetcher
import io.github.matheotaku4.overlayrics.util.buildUrl
import java.io.File
import java.io.IOException
import org.json.JSONObject

/**
 * Pochettes de morceau, comme sur le bureau : pochette du lecteur d'abord
 * (octets ou URI de la MediaSession), puis l'API iTunes Search
 * (`artworkUrl100` → `600x600bb`), puis MusicBrainz + Cover Art Archive.
 * Résultat mis en cache disque par morceau ; ne lève jamais d'exception.
 */
class CoverRepository(
    private val dir: File,
    private val http: HttpFetcher,
    private val binary: BinaryFetcher,
    private val uriBytes: (String) -> ByteArray? = { null },
) {
    data class Cover(val bytes: ByteArray, val source: String) {
        override fun equals(other: Any?): Boolean =
            other is Cover && source == other.source && bytes.contentEquals(other.bytes)

        override fun hashCode(): Int = 31 * bytes.contentHashCode() + source.hashCode()
    }

    private fun fileFor(track: TrackInfo): File = File(dir, TextMatch.trackKey(track) + ".cover")

    /** Pochette déjà en cache pour ce morceau. */
    fun cached(track: TrackInfo): Cover? {
        val file = fileFor(track)
        return try {
            if (file.isFile && file.length() in 1..MAX_COVER_BYTES) Cover(file.readBytes(), "cache") else null
        } catch (_: IOException) {
            null
        }
    }

    /** Cherche la pochette (lecteur → iTunes → Cover Art Archive) et la met en cache. */
    fun load(track: TrackInfo, artUri: String? = null, artBytes: ByteArray? = null): Cover? {
        cached(track)?.let { return it }
        val found = fromPlayer(artUri, artBytes)
            ?: fromItunes(track)
            ?: fromMusicBrainz(track)
            ?: return null
        try {
            dir.mkdirs()
            val file = fileFor(track)
            val tmp = File(dir, file.name + ".tmp")
            tmp.writeBytes(found.bytes)
            if (!tmp.renameTo(file)) {
                file.delete()
                if (!tmp.renameTo(file)) tmp.delete()
            }
        } catch (_: IOException) {
            // Cache facultatif.
        }
        return found
    }

    private fun fromPlayer(artUri: String?, artBytes: ByteArray?): Cover? {
        if (artBytes != null && artBytes.size in 1..MAX_COVER_BYTES) {
            return Cover(artBytes, "lecteur")
        }
        val uri = artUri?.trim().orEmpty()
        if (uri.isEmpty()) return null
        val bytes = when {
            uri.startsWith("http://") || uri.startsWith("https://") -> binary.getBytes(uri, MAX_COVER_BYTES)
            uri.startsWith("content://") || uri.startsWith("file://") -> uriBytes(uri)
            else -> null
        }
        return if (bytes != null && bytes.size in 1..MAX_COVER_BYTES) Cover(bytes, "lecteur") else null
    }

    private fun fromItunes(track: TrackInfo): Cover? {
        val title = TextMatch.cleanTitle(track.title)
        val artist = TextMatch.cleanArtist(track.artist)
        if (title.isEmpty()) return null
        val term = listOf(artist, title).filter { it.isNotBlank() }.joinToString(" ")
        val url = buildUrl(
            "https://itunes.apple.com/search",
            mapOf("term" to term, "entity" to "song", "limit" to "8", "media" to "music"),
        )
        return try {
            val result = http.get(url)
            if (result.status !in 200..299) return null
            val results = JSONObject(result.body).optJSONArray("results") ?: return null
            var bestScore = -1f
            var bestArt: String? = null
            for (i in 0 until results.length()) {
                val item = results.optJSONObject(i) ?: continue
                val name = item.optString("trackName").takeIf { it.isNotBlank() } ?: continue
                val artistName = item.optString("artistName").takeIf { it.isNotBlank() } ?: continue
                val art = item.optString("artworkUrl100").takeIf { it.isNotBlank() } ?: continue
                val duration = if (item.has("trackTimeMillis")) item.optLong("trackTimeMillis") else null
                val score = TextMatch.matchScore(track, name, artistName, duration)
                val titleOk = score.title >= 0.6f
                val artistOk = track.artist.isBlank() || score.artist >= 0.34f
                if (!titleOk || !artistOk) continue
                if (score.total > bestScore) {
                    bestScore = score.total
                    bestArt = art
                }
            }
            val art = bestArt ?: return null
            val hires = if (art.contains("100x100bb")) art.replace("100x100bb", "600x600bb") else art
            val bytes = binary.getBytes(hires, MAX_COVER_BYTES) ?: return null
            Cover(bytes, "iTunes")
        } catch (_: Exception) {
            null
        }
    }

    private fun fromMusicBrainz(track: TrackInfo): Cover? {
        val title = TextMatch.cleanTitle(track.title)
        val artist = TextMatch.cleanArtist(track.artist)
        if (title.isEmpty() || artist.isEmpty()) return null
        val query = "recording:\"${title.replace('"', ' ')}\" AND artist:\"${artist.replace('"', ' ')}\""
        val url = buildUrl(
            "https://musicbrainz.org/ws/2/recording",
            mapOf("query" to query, "fmt" to "json", "limit" to "5"),
        )
        return try {
            val result = http.get(url, mapOf("Accept" to "application/json"))
            if (result.status !in 200..299) return null
            val recordings = JSONObject(result.body).optJSONArray("recordings") ?: return null
            var bestCombined = -1f
            var bestReleases: List<String> = emptyList()
            for (i in 0 until recordings.length()) {
                val rec = recordings.optJSONObject(i) ?: continue
                val name = rec.optString("title")
                val credit = rec.optJSONArray("artist-credit")
                val artistName = buildList {
                    if (credit != null) {
                        for (j in 0 until credit.length()) {
                            credit.optJSONObject(j)?.optString("name")?.takeIf { it.isNotBlank() }?.let { add(it) }
                        }
                    }
                }.joinToString(", ")
                val length = if (rec.has("length") && !rec.isNull("length")) rec.optLong("length") else null
                val score = TextMatch.matchScore(track, name, artistName, length)
                if (!score.valid) continue
                val mbScore = rec.optInt("score", 0)
                if (mbScore < 70) continue
                val releasesJson = rec.optJSONArray("releases") ?: continue
                val releases = buildList {
                    for (j in 0 until releasesJson.length()) {
                        releasesJson.optJSONObject(j)?.optString("id")?.takeIf { it.isNotBlank() }?.let { add(it) }
                    }
                }
                if (releases.isEmpty()) continue
                val combined = score.total + mbScore / 1000f
                if (combined > bestCombined) {
                    bestCombined = combined
                    bestReleases = releases
                }
            }
            for (mbid in bestReleases.take(3)) {
                val bytes = binary.getBytes("https://coverartarchive.org/release/$mbid/front-500", MAX_COVER_BYTES)
                if (bytes != null && bytes.size in 1..MAX_COVER_BYTES) return Cover(bytes, "Cover Art Archive")
            }
            null
        } catch (_: Exception) {
            null
        }
    }

    companion object {
        const val MAX_COVER_BYTES = 12 * 1024 * 1024
    }
}
