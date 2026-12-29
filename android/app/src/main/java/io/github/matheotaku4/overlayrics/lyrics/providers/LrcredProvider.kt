package io.github.matheotaku4.overlayrics.lyrics.providers

import io.github.matheotaku4.overlayrics.lyrics.LrcParser
import io.github.matheotaku4.overlayrics.lyrics.LyricsDoc
import io.github.matheotaku4.overlayrics.lyrics.ProviderException
import io.github.matheotaku4.overlayrics.lyrics.TextMatch
import io.github.matheotaku4.overlayrics.media.TrackInfo
import io.github.matheotaku4.overlayrics.util.HttpFetcher
import io.github.matheotaku4.overlayrics.util.buildUrl
import kotlin.math.roundToLong
import org.json.JSONObject

/**
 * Fournisseur lrc.red (<https://lrc.red>), sans clé.
 * `GET /search.json?q=` puis `GET /s/{ISRC}.json` et le fichier LRC enrichi
 * (`files.lrc`). Le TTML de lrc.red n'est pas analysé dans cette version : le
 * LRC enrichi porte déjà les horodatages de mots. Le crédit « Lyrics from
 * lrc.red » est obligatoire et toujours affiché.
 */
class LrcredProvider(private val http: HttpFetcher, appVersion: String) {
    private val headers = mapOf(
        "X-Client-ID" to "Overlayrics/$appVersion (Android; $PROJECT_URL); $CONTACT",
    )

    /** Recherche automatique ; null si aucune correspondance valable. */
    fun auto(track: TrackInfo): LyricsDoc? {
        val title = TextMatch.cleanTitle(track.title)
        val artist = TextMatch.cleanArtist(track.artist)
        if (title.isEmpty() || artist.isEmpty()) return null

        val hitsRes = http.get(buildUrl("$BASE/search.json", mapOf("q" to "$title $artist")), headers)
        if (hitsRes.status == 404) return null
        if (hitsRes.status != 200) throw httpError("lrc.red", hitsRes.status)
        val hits = JSONObject(hitsRes.body).optJSONArray("hits") ?: return null

        var bestIsrc: String? = null
        var bestTotal = -1f
        for (i in 0 until minOf(hits.length(), 12)) {
            val hit = hits.optJSONObject(i) ?: continue
            val isrc = hit.str("isrc").trim()
            if (!validIsrc(isrc)) continue
            val hitTitle = hit.str("title").trim()
            val hitArtist = hit.str("artist").trim()
            if (hitTitle.isEmpty() || hitArtist.isEmpty()) continue
            val durationMs = hit.positiveDouble("duration")?.let { (it * 1000.0).roundToLong() }
            val score = TextMatch.matchScore(track, hitTitle, hitArtist, durationMs)
            if (!score.valid) continue
            if (bestIsrc == null || score.total > bestTotal) {
                bestIsrc = isrc
                bestTotal = score.total
            }
        }
        val isrc = bestIsrc ?: return null

        val metaRes = http.get("$BASE/s/$isrc.json", headers)
        if (metaRes.status == 404) return null
        if (metaRes.status != 200) throw httpError("lrc.red", metaRes.status)
        val meta = JSONObject(metaRes.body)
        val files = meta.optJSONObject("files") ?: JSONObject()
        val lrcUrl = files.str("lrc").trim()
        if (!lrcUrl.startsWith("$BASE/")) return null
        val lrcRes = http.get(lrcUrl, headers)
        if (lrcRes.status == 404) return null
        if (lrcRes.status != 200) throw httpError("lrc.red", lrcRes.status)
        val parsed = LrcParser.parse(lrcRes.body) ?: return null
        if (parsed.isEmpty) return null

        return parsed.copy(
            sourceId = SOURCE_ID,
            sourceLabel = SOURCE_LABEL,
            credit = CREDIT,
            title = meta.str("title").trim().takeIf { it.isNotEmpty() } ?: parsed.title,
            artist = meta.str("artist").trim().takeIf { it.isNotEmpty() } ?: parsed.artist,
            album = meta.str("album").trim().takeIf { it.isNotEmpty() } ?: parsed.album,
            durationMs = meta.positiveDouble("duration")?.let { (it * 1000.0).roundToLong() }
                ?: parsed.durationMs,
        )
    }

    private fun httpError(service: String, status: Int): ProviderException = when (status) {
        429 -> ProviderException("débit limité par $service")
        in 500..599 -> ProviderException("$service indisponible (HTTP $status)")
        else -> ProviderException("$service : HTTP $status")
    }

    companion object {
        const val BASE = "https://lrc.red"
        const val SOURCE_ID = "lrcred"
        const val SOURCE_LABEL = "lrc.red"
        const val CREDIT = "Lyrics from lrc.red"
        const val PROJECT_URL = "https://github.com/Matheotaku4/Overlayrics"
        const val CONTACT = "matheobeucler1@gmail.com"

        fun validIsrc(isrc: String): Boolean {
            if (isrc.isEmpty() || isrc.length > 32) return false
            return isrc.all { it in 'A'..'Z' || it in 'a'..'z' || it in '0'..'9' || it == '-' }
        }
    }
}
