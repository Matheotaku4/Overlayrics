package io.github.matheotaku4.overlayrics.lyrics

import org.json.JSONArray
import org.json.JSONObject

/** Sérialisation JSON du cache disque des paroles. Pure Kotlin (org.json). */
object LyricsCache {
    fun encode(doc: LyricsDoc): String {
        val obj = JSONObject()
        obj.put("sync", doc.sync.name)
        obj.put("instrumental_only", doc.instrumentalOnly)
        obj.put("source_id", doc.sourceId)
        obj.put("source_label", doc.sourceLabel)
        doc.credit?.let { obj.put("credit", it) }
        doc.title?.let { obj.put("title", it) }
        doc.artist?.let { obj.put("artist", it) }
        doc.album?.let { obj.put("album", it) }
        doc.durationMs?.let { obj.put("duration_ms", it) }
        val lines = JSONArray()
        for (line in doc.lines) {
            val lineObj = JSONObject()
            lineObj.put("start_ms", line.startMs)
            lineObj.put("end_ms", line.endMs)
            lineObj.put("text", line.text)
            val words = JSONArray()
            for (word in line.words) {
                val wordObj = JSONObject()
                wordObj.put("text", word.text)
                wordObj.put("start_ms", word.startMs)
                wordObj.put("end_ms", word.endMs)
                words.put(wordObj)
            }
            lineObj.put("words", words)
            lines.put(lineObj)
        }
        obj.put("lines", lines)
        return obj.toString()
    }

    fun decode(raw: String): LyricsDoc? {
        return try {
            val obj = JSONObject(raw)
            val sync = SyncLevel.entries.firstOrNull { it.name == obj.optString("sync") } ?: return null
            val linesJson = obj.optJSONArray("lines") ?: JSONArray()
            val lines = ArrayList<LyricLine>(linesJson.length())
            for (i in 0 until linesJson.length()) {
                val lineObj = linesJson.optJSONObject(i) ?: continue
                val wordsJson = lineObj.optJSONArray("words") ?: JSONArray()
                val words = ArrayList<LyricWord>(wordsJson.length())
                for (j in 0 until wordsJson.length()) {
                    val wordObj = wordsJson.optJSONObject(j) ?: continue
                    words.add(
                        LyricWord(
                            text = wordObj.optString("text"),
                            startMs = wordObj.optLong("start_ms"),
                            endMs = wordObj.optLong("end_ms"),
                        ),
                    )
                }
                lines.add(
                    LyricLine(
                        startMs = lineObj.optLong("start_ms"),
                        endMs = lineObj.optLong("end_ms"),
                        text = lineObj.optString("text"),
                        words = words,
                    ),
                )
            }
            val doc = LyricsDoc(
                sync = sync,
                lines = lines,
                instrumentalOnly = obj.optBoolean("instrumental_only", false),
                sourceId = obj.optString("source_id"),
                sourceLabel = obj.optString("source_label"),
                credit = nullableString(obj, "credit"),
                title = nullableString(obj, "title"),
                artist = nullableString(obj, "artist"),
                album = nullableString(obj, "album"),
                durationMs = if (obj.has("duration_ms") && !obj.isNull("duration_ms")) {
                    obj.optLong("duration_ms")
                } else {
                    null
                },
            )
            if (doc.isEmpty) null else doc
        } catch (_: Exception) {
            null
        }
    }

    private fun nullableString(obj: JSONObject, key: String): String? {
        if (!obj.has(key) || obj.isNull(key)) return null
        return obj.optString(key).takeIf { it.isNotEmpty() }
    }
}
