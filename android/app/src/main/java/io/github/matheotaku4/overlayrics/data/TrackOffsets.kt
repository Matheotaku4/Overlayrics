package io.github.matheotaku4.overlayrics.data

import org.json.JSONObject

/**
 * Décalages mémorisés par morceau, sérialisés en JSON dans les préférences.
 * Pure Kotlin (org.json), testable sur la JVM.
 */
object TrackOffsets {
    const val MAX_ENTRIES = 200

    fun decode(raw: String?): Map<String, Int> {
        if (raw.isNullOrBlank()) return emptyMap()
        return try {
            val obj = JSONObject(raw)
            val out = LinkedHashMap<String, Int>()
            for (key in obj.keys()) {
                val value = obj.optInt(key, 0)
                if (value != 0) out[key] = value
            }
            out
        } catch (_: Exception) {
            emptyMap()
        }
    }

    fun encode(map: Map<String, Int>): String {
        val obj = JSONObject()
        for ((key, value) in map) {
            if (value != 0) obj.put(key, value)
        }
        return obj.toString()
    }

    fun withOffset(map: Map<String, Int>, key: String, offsetMs: Int): Map<String, Int> {
        val next = LinkedHashMap(map)
        if (offsetMs == 0) next.remove(key) else next[key] = offsetMs
        while (next.size > MAX_ENTRIES) {
            val first = next.keys.first()
            next.remove(first)
        }
        return next
    }
}
