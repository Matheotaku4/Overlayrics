package io.github.matheotaku4.overlayrics.lyrics.providers

import io.github.matheotaku4.overlayrics.lyrics.Formats
import io.github.matheotaku4.overlayrics.lyrics.LyricsDoc
import io.github.matheotaku4.overlayrics.lyrics.LyricsFormat
import io.github.matheotaku4.overlayrics.lyrics.ProviderException
import io.github.matheotaku4.overlayrics.lyrics.SourceCredit
import io.github.matheotaku4.overlayrics.lyrics.SyncLevel
import io.github.matheotaku4.overlayrics.lyrics.TextMatch
import io.github.matheotaku4.overlayrics.media.TrackInfo
import io.github.matheotaku4.overlayrics.util.HttpFetcher
import io.github.matheotaku4.overlayrics.util.buildUrl
import kotlin.math.roundToLong
import org.json.JSONArray
import org.json.JSONObject

/**
 * Unison (<https://unison.betterlyrics.org>), base communautaire de Better
 * Lyrics. Sans clé. La recherche par titre + artiste suffit (pas besoin
 * d'identifiant vidéo). Chaque document porte un crédit `SourceCredit` avec le
 * service, la page du morceau et le contributeur.
 */
class UnisonProvider(private val http: HttpFetcher) : LyricsProvider {
    override val id: String = SOURCE_ID
    override val label: String = SOURCE_LABEL

    override fun auto(track: TrackInfo): FetchedLyrics? {
        val song = TextMatch.cleanTitle(track.title)
        val artist = TextMatch.cleanArtist(track.artist)
        if (song.isEmpty() || artist.isEmpty()) return null
        val params = LinkedHashMap<String, String>()
        params["song"] = song
        params["artist"] = artist
        val album = track.album.trim()
        if (album.isNotEmpty()) params["album"] = album
        if (track.durationMs != null && track.durationMs > 0) {
            params["duration"] = ((track.durationMs + 500) / 1000).toString()
        }
        val item = getLyricsByQuery(params) ?: return null
        return buildFetched(item)
    }

    override fun search(query: String, hint: TrackInfo?): List<LyricsCandidate> {
        val q = query.trim()
        if (q.isEmpty()) return emptyList()
        val res = http.get(buildUrl("$BASE/lyrics/search", mapOf("q" to q, "limit" to "12")))
        if (res.status == 404) return emptyList()
        if (res.status != 200) throw httpError(res.status)
        val env = parseEnvelope(res.body) ?: throw ProviderException("Unison : réponse illisible")
        if (!env.optBoolean("success", false)) {
            val code = env.str("code")
            if (code == "NOT_FOUND") return emptyList()
            throw envelopeError(env)
        }
        val items = env.optJSONArray("data") ?: return emptyList()
        val out = ArrayList<LyricsCandidate>(items.length())
        for (i in 0 until items.length()) {
            val item = items.optJSONObject(i) ?: continue
            val format = item.str("format").ifEmpty { "plain" }
            val syncType = item.str("syncType")
            val (sync, formatLabel) = syncAndFormat(format, syncType)
            val videoId = item.str("videoId").takeIf { it.isNotBlank() }
            val numericId = if (item.has("id") && !item.isNull("id")) item.optLong("id") else null
            val pageId = videoId ?: numericId?.toString().orEmpty()
            if (pageId.isEmpty()) continue
            val preview = StringBuilder("$formatLabel · ${syncLabel(sync)}")
            val confidence = item.str("confidence")
            if (confidence.isNotBlank()) preview.append(" · confiance $confidence")
            val submitterName = item.optJSONObject("submitter")?.str("displayName").orEmpty()
            if (submitterName.isNotBlank()) preview.append(" · par $submitterName")
            val duration = item.positiveDouble("duration")
            val matchScore = item.optDouble("matchScore", Double.NaN).takeIf { it.isFinite() }?.toFloat()
            out.add(
                LyricsCandidate(
                    source = SOURCE_ID,
                    sourceLabel = SOURCE_LABEL,
                    id = pageId,
                    title = item.str("song"),
                    artist = item.str("artist"),
                    album = item.str("album"),
                    durationMs = durationMs(duration),
                    sync = sync,
                    formatLabel = formatLabel,
                    preview = preview.toString(),
                    score = matchScore ?: 0.5f,
                    fetch = FetchRef.Unison(
                        videoId = videoId,
                        numericId = numericId,
                        song = item.str("song"),
                        artist = item.str("artist"),
                        album = item.str("album"),
                        durationSec = duration?.roundToLong(),
                    ),
                ),
            )
        }
        return out
    }

    override fun fetch(ref: FetchRef): FetchedLyrics {
        val r = ref as? FetchRef.Unison
            ?: throw ProviderException("Unison : référence de candidat invalide")
        val videoId = r.videoId
        val item: JSONObject = when {
            !videoId.isNullOrBlank() -> {
                getLyricsByQuery(mapOf("v" to videoId)) ?: throw ProviderException("Unison : paroles introuvables")
            }
            r.numericId != null -> {
                val res = http.get("$BASE/lyrics/${r.numericId}")
                if (res.status == 404) throw ProviderException("Unison : paroles introuvables")
                if (res.status != 200) throw httpError(res.status)
                val env = parseEnvelope(res.body) ?: throw ProviderException("Unison : réponse illisible")
                if (!env.optBoolean("success", false)) {
                    if (env.str("code") == "NOT_FOUND") throw ProviderException("Unison : paroles introuvables")
                    throw envelopeError(env)
                }
                env.optJSONObject("data") ?: throw ProviderException("Unison : paroles introuvables")
            }
            else -> {
                val params = LinkedHashMap<String, String>()
                params["song"] = r.song
                params["artist"] = r.artist
                if (r.album.isNotBlank()) params["album"] = r.album
                if (r.durationSec != null) params["duration"] = r.durationSec.toString()
                getLyricsByQuery(params) ?: throw ProviderException("Unison : paroles introuvables")
            }
        }
        return buildFetched(item) ?: throw ProviderException("Unison : paroles introuvables")
    }

    /** GET /lyrics?... ; null si l'API répond NOT_FOUND, exception sinon. */
    private fun getLyricsByQuery(query: Map<String, String>): JSONObject? {
        val res = http.get(buildUrl("$BASE/lyrics", query))
        if (res.status != 200) {
            val env = runCatching { parseEnvelope(res.body) }.getOrNull()
            if (env != null) {
                val code = env.str("code")
                val msg = env.str("error").ifBlank { env.str("hint") }
                when (code) {
                    "NOT_FOUND" -> return null
                    "LOOKUP_PENDING" -> throw ProviderException("Unison : correspondance en cours, réessayez")
                    "RATE_LIMITED", "RATE_LIMIT_EXCEEDED" -> throw ProviderException("débit limité par Unison")
                    else -> {
                        if (res.status == 404) return null
                        throw ProviderException(
                            "Unison${if (code.isNotBlank()) " $code" else ""} : ${msg.ifBlank { "HTTP ${res.status}" }}",
                        )
                    }
                }
            }
            if (res.status == 404) return null
            throw httpError(res.status)
        }
        val env = parseEnvelope(res.body) ?: throw ProviderException("Unison : réponse illisible")
        if (env.optBoolean("success", false)) {
            return env.optJSONObject("data")
        }
        return when (env.str("code")) {
            "NOT_FOUND" -> null
            "RATE_LIMITED", "RATE_LIMIT_EXCEEDED" -> throw ProviderException("débit limité par Unison")
            else -> throw envelopeError(env)
        }
    }

    private fun buildFetched(item: JSONObject): FetchedLyrics? {
        val lyrics = item.str("lyrics")
        if (lyrics.isBlank()) return null
        val format = item.str("format").ifEmpty { "plain" }
        val syncType = item.str("syncType")
        val parsed = Formats.parseFormat(lyrics, format)
            ?: throw ProviderException("Unison : format de paroles illisible")
        val videoId = item.str("videoId").takeIf { it.isNotBlank() }
        val numericId = if (item.has("id") && !item.isNull("id")) item.optLong("id") else null
        val pageId = videoId ?: numericId?.toString().orEmpty()
        val submitter = item.optJSONObject("submitter")
        val submitterName = submitter?.str("displayName")?.trim()?.takeIf { it.isNotEmpty() }
        val keyId = submitter?.str("keyId")?.trim()?.takeIf { it.isNotEmpty() }
        val title = item.str("song")
        val artist = item.str("artist")
        val album = item.str("album")
        val duration = item.positiveDouble("duration")
        var doc: LyricsDoc = parsed.copy(
            sourceId = SOURCE_ID,
            sourceLabel = SOURCE_LABEL,
            credit = SourceCredit(
                service = "Unison",
                url = "$WEB_BASE/song/$pageId",
                submitter = submitterName,
                submitterUrl = keyId?.let { "$WEB_BASE/curator/$it" },
            ),
            title = title.ifBlank { parsed.title },
            artist = artist.ifBlank { parsed.artist },
            album = album.ifBlank { parsed.album },
            durationMs = durationMs(duration) ?: parsed.durationMs,
        )
        val (_, formatLabel) = syncAndFormat(format, syncType)
        // `syncType: linesync` sur un TTML à mots : le fournisseur sait mieux,
        // on redescend en synchronisation par ligne.
        if (syncType.equals("linesync", ignoreCase = true) && doc.format == LyricsFormat.TTML) {
            doc = doc.copy(
                sync = SyncLevel.LINE,
                lines = doc.lines.map { line ->
                    line.copy(
                        words = line.words.map { it.copy(parts = emptyList()) },
                        background = line.background.map { it.copy(parts = emptyList()) },
                    )
                },
            ).refreshed()
        }
        val candidate = LyricsCandidate(
            source = SOURCE_ID,
            sourceLabel = SOURCE_LABEL,
            id = pageId,
            title = title,
            artist = artist,
            album = album,
            durationMs = durationMs(duration),
            sync = doc.sync,
            formatLabel = formatLabel,
            preview = doc.preview(3),
            score = 0.9f,
            fetch = FetchRef.Unison(
                videoId = videoId,
                numericId = numericId,
                song = title,
                artist = artist,
                album = album,
                durationSec = duration?.roundToLong(),
            ),
        )
        return FetchedLyrics(doc, candidate)
    }

    private fun parseEnvelope(body: String): JSONObject? =
        try {
            JSONObject(body)
        } catch (_: Exception) {
            null
        }

    private fun envelopeError(env: JSONObject): ProviderException {
        val code = env.str("code")
        val msg = env.str("error").ifBlank { env.str("hint") }.ifBlank { "réponse Unison en échec" }
        return ProviderException("Unison${if (code.isNotBlank()) " $code" else ""}: $msg")
    }

    private fun httpError(status: Int): ProviderException = when (status) {
        429 -> ProviderException("débit limité par Unison")
        in 500..599 -> ProviderException("Unison indisponible (HTTP $status)")
        else -> ProviderException("Unison : HTTP $status")
    }

    private fun durationMs(seconds: Double?): Long? =
        seconds?.takeIf { it > 0.0 }?.let { (it * 1000.0).roundToLong() }

    companion object {
        const val BASE = "https://unison.betterlyrics.org"
        const val WEB_BASE = "https://unison.betterlyrics.org"
        const val SOURCE_ID = "unison"
        const val SOURCE_LABEL = "Unison"

        fun syncAndFormat(format: String, syncType: String): Pair<SyncLevel, String> =
            when (format.lowercase()) {
                "ttml" -> {
                    val sync = if (syncType.equals("richsync", ignoreCase = true)) {
                        SyncLevel.SYLLABLE
                    } else {
                        SyncLevel.LINE
                    }
                    sync to "TTML"
                }
                "lrc" -> SyncLevel.LINE to "LRC"
                else -> SyncLevel.PLAIN to "Texte"
            }

        private fun syncLabel(sync: SyncLevel): String = when (sync) {
            SyncLevel.PLAIN -> "texte simple"
            SyncLevel.LINE -> "ligne"
            SyncLevel.WORD -> "mot"
            SyncLevel.SYLLABLE -> "syllabe"
        }
    }
}
