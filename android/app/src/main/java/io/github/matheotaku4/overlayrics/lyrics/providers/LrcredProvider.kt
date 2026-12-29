package io.github.matheotaku4.overlayrics.lyrics.providers

import io.github.matheotaku4.overlayrics.lyrics.LrcParser
import io.github.matheotaku4.overlayrics.lyrics.LyricsDoc
import io.github.matheotaku4.overlayrics.lyrics.LyricsFormat
import io.github.matheotaku4.overlayrics.lyrics.ProviderException
import io.github.matheotaku4.overlayrics.lyrics.SourceCredit
import io.github.matheotaku4.overlayrics.lyrics.SyncLevel
import io.github.matheotaku4.overlayrics.lyrics.TextMatch
import io.github.matheotaku4.overlayrics.lyrics.TtmlParser
import io.github.matheotaku4.overlayrics.media.TrackInfo
import io.github.matheotaku4.overlayrics.util.HttpFetcher
import io.github.matheotaku4.overlayrics.util.buildUrl
import kotlin.math.roundToLong
import org.json.JSONObject

/**
 * Fournisseur lrc.red (<https://lrc.red>), sans clé.
 * `GET /search.json?q=` puis `GET /s/{ISRC}.json` et ses fichiers : TTML
 * (horodatage mot à mot) en priorité, LRC enrichi en repli. Seules les URL
 * `https://lrc.red/` sont téléchargées, avec l'en-tête `X-Client-ID`. Le crédit
 * « Lyrics from lrc.red » est obligatoire et toujours affiché.
 */
class LrcredProvider(private val http: HttpFetcher, appVersion: String) : LyricsProvider {
    override val id: String = SOURCE_ID
    override val label: String = SOURCE_LABEL
    private val headers = mapOf(
        "X-Client-ID" to "Overlayrics/$appVersion (Android; $PROJECT_URL); $CONTACT",
    )

    /** Recherche automatique ; null si aucune correspondance valable. */
    override fun auto(track: TrackInfo): FetchedLyrics? {
        val title = TextMatch.cleanTitle(track.title)
        val artist = TextMatch.cleanArtist(track.artist)
        if (title.isEmpty() || artist.isEmpty()) return null

        val hitsRes = http.get(buildUrl("$BASE/search.json", mapOf("q" to "$title $artist")), headers)
        if (hitsRes.status == 404) return null
        if (hitsRes.status != 200) throw httpError(hitsRes.status)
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
            val durationMs = durationMs(hit.positiveDouble("duration"))
            val score = TextMatch.matchScore(track, hitTitle, hitArtist, durationMs)
            if (!score.valid) continue
            if (bestIsrc == null || score.total > bestTotal) {
                bestIsrc = isrc
                bestTotal = score.total
            }
        }
        val isrc = bestIsrc ?: return null
        return fetchDoc(isrc, missingIsNull = true)?.let { fetched ->
            val candidate = fetched.candidate
            if (candidate != null) fetched.copy(candidate = candidate.copy(score = bestTotal)) else fetched
        }
    }

    /** Recherche manuelle dans lrc.red (20 premiers résultats). */
    override fun search(query: String, hint: TrackInfo?): List<LyricsCandidate> {
        val q = query.trim()
        if (q.isEmpty()) return emptyList()
        val res = http.get(buildUrl("$BASE/search.json", mapOf("q" to q)), headers)
        if (res.status == 404) return emptyList()
        if (res.status != 200) throw httpError(res.status)
        val hits = JSONObject(res.body).optJSONArray("hits") ?: return emptyList()
        val out = ArrayList<LyricsCandidate>()
        for (i in 0 until minOf(hits.length(), 20)) {
            val hit = hits.optJSONObject(i) ?: continue
            hitToCandidate(hit, hint)?.let { out.add(it) }
        }
        return out
    }

    /** Récupère les paroles d'un ISRC (métadonnées, TTML puis LRC). */
    override fun fetch(ref: FetchRef): FetchedLyrics {
        val r = ref as? FetchRef.Lrcred
            ?: throw ProviderException("lrc.red : référence de candidat invalide")
        return fetchDoc(r.isrc.trim(), missingIsNull = false) ?: throw ProviderException("lrc.red : paroles introuvables")
    }

    private fun fetchDoc(isrc: String, missingIsNull: Boolean): FetchedLyrics? {
        if (!validIsrc(isrc)) {
            if (missingIsNull) return null
            throw ProviderException("lrc.red : ISRC invalide")
        }
        val metaRes = getText("$BASE/s/$isrc.json")
        if (metaRes == null) {
            if (missingIsNull) return null
            throw ProviderException("lrc.red : paroles introuvables")
        }
        val meta = try {
            JSONObject(metaRes)
        } catch (e: Exception) {
            throw ProviderException("lrc.red : réponse illisible")
        }
        val files = meta.optJSONObject("files") ?: JSONObject()
        val ttmlUrl = files.str("ttml").trim()
        val lrcUrl = files.str("lrc").trim()

        var doc: LyricsDoc? = null
        var lastErr: String? = null
        var attempted = false

        if (ttmlUrl.isNotEmpty()) {
            attempted = true
            if (!isLrcRedUrl(ttmlUrl)) {
                lastErr = "URL lrc.red refusée : $ttmlUrl"
            } else {
                val xml = try {
                    getText(ttmlUrl)
                } catch (e: ProviderException) {
                    lastErr = e.message
                    null
                }
                if (xml != null) {
                    try {
                        val parsed = TtmlParser.parse(xml)
                        if (parsed != null && parsed.lines.isNotEmpty()) doc = parsed
                    } catch (e: Exception) {
                        lastErr = e.message ?: "TTML illisible"
                    }
                }
            }
        }
        if (doc == null && lrcUrl.isNotEmpty()) {
            attempted = true
            if (!isLrcRedUrl(lrcUrl)) {
                lastErr = "URL lrc.red refusée : $lrcUrl"
            } else {
                val text = try {
                    getText(lrcUrl)
                } catch (e: ProviderException) {
                    lastErr = e.message
                    null
                }
                if (text != null) {
                    try {
                        val parsed = LrcParser.parse(text)
                        if (parsed != null && !parsed.isEmpty) {
                            doc = parsed.copy(
                                format = if (parsed.sync == SyncLevel.WORD) {
                                    LyricsFormat.ENHANCED_LRC
                                } else {
                                    LyricsFormat.LRC
                                },
                            )
                        }
                    } catch (e: Exception) {
                        lastErr = e.message ?: "LRC illisible"
                    }
                }
            }
        }
        if (doc == null) {
            if (!attempted) throw ProviderException("aucun fichier de paroles lrc.red")
            if (missingIsNull && lastErr == null) return null
            if (missingIsNull && lastErr == "lrc.red : paroles introuvables") return null
            throw ProviderException(lastErr ?: "lrc.red : paroles introuvables")
        }

        val parsed = doc
        val title = meta.str("title").trim().ifEmpty { parsed.title.orEmpty() }
        val artist = meta.str("artist").trim().ifEmpty { parsed.artist.orEmpty() }
        val album = meta.str("album").trim().ifEmpty { parsed.album.orEmpty() }
        val duration = durationMs(meta.positiveDouble("duration")) ?: parsed.durationMs
        val page = meta.str("page").trim().ifEmpty { "$BASE/s/$isrc" }
        val finalDoc = parsed.copy(
            sourceId = SOURCE_ID,
            sourceLabel = SOURCE_LABEL,
            credit = SourceCredit(service = "lrc.red", url = page),
            title = title.ifBlank { null },
            artist = artist.ifBlank { null },
            album = album.ifBlank { null },
            durationMs = duration,
        )
        val candidate = LyricsCandidate(
            source = SOURCE_ID,
            sourceLabel = SOURCE_LABEL,
            id = isrc,
            title = title,
            artist = artist,
            album = album,
            durationMs = duration,
            sync = finalDoc.sync,
            formatLabel = finalDoc.format.label,
            preview = finalDoc.preview(3),
            score = 0.9f,
            fetch = FetchRef.Lrcred(isrc),
        )
        return FetchedLyrics(finalDoc, candidate)
    }

    /** Télécharge un texte lrc.red ; null sur 404, exception sur les autres erreurs. */
    private fun getText(url: String): String? {
        if (!isLrcRedUrl(url)) throw ProviderException("URL lrc.red refusée : $url")
        val res = http.get(url, headers)
        return when {
            res.status == 404 -> null
            res.status == 200 -> res.body
            else -> throw httpError(res.status)
        }
    }

    private fun hitToCandidate(hit: JSONObject, hint: TrackInfo?): LyricsCandidate? {
        val isrc = hit.str("isrc").trim()
        if (!validIsrc(isrc)) return null
        val title = hit.str("title").trim()
        val artist = hit.str("artist").trim()
        if (title.isEmpty() || artist.isEmpty()) return null
        val dur = durationMs(hit.positiveDouble("duration"))
        val score = if (hint != null) {
            TextMatch.matchScore(hint, title, artist, dur).total * 0.5f
        } else {
            0.5f
        }
        val year = if (hit.has("year") && !hit.isNull("year")) hit.optLong("year").takeIf { it > 0 } else null
        val preview = if (year != null) "ISRC $isrc · $year" else "ISRC $isrc"
        return LyricsCandidate(
            source = SOURCE_ID,
            sourceLabel = SOURCE_LABEL,
            id = isrc,
            title = title,
            artist = artist,
            album = hit.str("album").trim(),
            durationMs = dur,
            sync = SyncLevel.WORD,
            formatLabel = "TTML",
            preview = preview,
            score = score,
            fetch = FetchRef.Lrcred(isrc),
        )
    }

    private fun httpError(status: Int): ProviderException = when (status) {
        429 -> ProviderException("débit limité par lrc.red")
        in 500..599 -> ProviderException("lrc.red indisponible (HTTP $status)")
        else -> ProviderException("lrc.red : HTTP $status")
    }

    private fun durationMs(seconds: Double?): Long? =
        seconds?.takeIf { it > 0.0 }?.let { (it * 1000.0).roundToLong() }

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

        fun isLrcRedUrl(url: String): Boolean = url.startsWith("$BASE/")
    }
}
