package io.github.matheotaku4.overlayrics.lyrics

import org.json.JSONArray
import org.json.JSONObject

/** Sérialisation JSON du cache disque des paroles. Pure Kotlin (org.json). */
object LyricsCache {
    fun encode(doc: LyricsDoc): String {
        val obj = JSONObject()
        obj.put("sync", doc.sync.name)
        obj.put("format", doc.format.name)
        obj.put("instrumental_only", doc.instrumentalOnly)
        obj.put("source_id", doc.sourceId)
        obj.put("source_label", doc.sourceLabel)
        doc.credit?.let { c ->
            val credit = JSONObject()
            credit.put("service", c.service)
            credit.put("url", c.url)
            c.submitter?.let { credit.put("submitter", it) }
            c.submitterUrl?.let { credit.put("submitter_url", it) }
            obj.put("credit_obj", credit)
            // Compatibilité avec l'ancien format texte.
            obj.put("credit", c.text())
        }
        doc.title?.let { obj.put("title", it) }
        doc.artist?.let { obj.put("artist", it) }
        doc.album?.let { obj.put("album", it) }
        doc.durationMs?.let { obj.put("duration_ms", it) }
        doc.language?.let { obj.put("language", it) }
        obj.put("rtl", doc.rtl)
        obj.put("duet", doc.duet)
        doc.primaryAgent?.let { obj.put("primary_agent", it) }
        val lines = JSONArray()
        for (line in doc.lines) {
            val lineObj = JSONObject()
            lineObj.put("start_ms", line.startMs)
            lineObj.put("end_ms", line.endMs)
            lineObj.put("text", line.text)
            line.instrumental.let { lineObj.put("instrumental", it) }
            line.agent?.let { lineObj.put("agent", it) }
            line.singer?.let { lineObj.put("singer", it) }
            lineObj.put("words", wordsToJson(line.words))
            lineObj.put("background", wordsToJson(line.background))
            lines.put(lineObj)
        }
        obj.put("lines", lines)
        return obj.toString()
    }

    private fun wordsToJson(words: List<LyricWord>): JSONArray {
        val arr = JSONArray()
        for (word in words) {
            val wordObj = JSONObject()
            wordObj.put("text", word.text)
            wordObj.put("start_ms", word.startMs)
            wordObj.put("end_ms", word.endMs)
            if (word.parts.isNotEmpty()) {
                val parts = JSONArray()
                for (part in word.parts) {
                    val p = JSONObject()
                    p.put("text", part.text)
                    p.put("start_ms", part.startMs)
                    p.put("end_ms", part.endMs)
                    p.put("timed", part.timed)
                    parts.put(p)
                }
                wordObj.put("parts", parts)
            }
            arr.put(wordObj)
        }
        return arr
    }

    fun decode(raw: String): LyricsDoc? {
        return try {
            val obj = JSONObject(raw)
            val sync = SyncLevel.fromName(obj.optString("sync")) ?: return null
            val linesJson = obj.optJSONArray("lines") ?: JSONArray()
            val lines = ArrayList<LyricLine>(linesJson.length())
            for (i in 0 until linesJson.length()) {
                val lineObj = linesJson.optJSONObject(i) ?: continue
                val words = wordsFromJson(lineObj.optJSONArray("words"))
                val background = wordsFromJson(lineObj.optJSONArray("background"))
                lines.add(
                    LyricLine(
                        startMs = lineObj.optLong("start_ms"),
                        endMs = lineObj.optLong("end_ms"),
                        text = lineObj.optString("text"),
                        words = words,
                        background = background,
                        agent = nullableString(lineObj, "agent"),
                        singer = nullableString(lineObj, "singer"),
                        instrumental = lineObj.optBoolean("instrumental", false),
                    ),
                )
            }
            val credit = obj.optJSONObject("credit_obj")?.let { c ->
                SourceCredit(
                    service = c.optString("service"),
                    url = c.optString("url"),
                    submitter = nullableString(c, "submitter"),
                    submitterUrl = nullableString(c, "submitter_url"),
                )
            } ?: nullableString(obj, "credit")?.let { SourceCredit(service = it.removePrefix("Lyrics from "), url = "") }
            val doc = LyricsDoc(
                sync = sync,
                format = LyricsFormat.fromName(obj.optString("format")),
                lines = lines,
                instrumentalOnly = obj.optBoolean("instrumental_only", false),
                sourceId = obj.optString("source_id"),
                sourceLabel = obj.optString("source_label"),
                credit = credit,
                title = nullableString(obj, "title"),
                artist = nullableString(obj, "artist"),
                album = nullableString(obj, "album"),
                durationMs = if (obj.has("duration_ms") && !obj.isNull("duration_ms")) {
                    obj.optLong("duration_ms")
                } else {
                    null
                },
                language = nullableString(obj, "language"),
                rtl = obj.optBoolean("rtl", false),
                duet = obj.optBoolean("duet", false),
                primaryAgent = nullableString(obj, "primary_agent"),
            )
            if (doc.isEmpty) null else doc
        } catch (_: Exception) {
            null
        }
    }

    private fun wordsFromJson(wordsJson: JSONArray?): List<LyricWord> {
        if (wordsJson == null) return emptyList()
        val words = ArrayList<LyricWord>(wordsJson.length())
        for (j in 0 until wordsJson.length()) {
            val wordObj = wordsJson.optJSONObject(j) ?: continue
            val partsJson = wordObj.optJSONArray("parts")
            val parts = if (partsJson == null) {
                emptyList()
            } else {
                (0 until partsJson.length()).mapNotNull { k ->
                    val p = partsJson.optJSONObject(k) ?: return@mapNotNull null
                    LyricPart(
                        text = p.optString("text"),
                        startMs = p.optLong("start_ms"),
                        endMs = p.optLong("end_ms"),
                        timed = p.optBoolean("timed", true),
                    )
                }
            }
            words.add(
                LyricWord(
                    text = wordObj.optString("text"),
                    startMs = wordObj.optLong("start_ms"),
                    endMs = wordObj.optLong("end_ms"),
                    parts = parts,
                ),
            )
        }
        return words
    }

    private fun nullableString(obj: JSONObject, key: String): String? {
        if (!obj.has(key) || obj.isNull(key)) return null
        return obj.optString(key).takeIf { it.isNotEmpty() }
    }
}
