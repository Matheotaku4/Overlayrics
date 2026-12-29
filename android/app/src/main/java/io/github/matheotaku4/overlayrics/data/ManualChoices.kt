package io.github.matheotaku4.overlayrics.data

import org.json.JSONObject

/**
 * Choix manuels de paroles par morceau (sélection dans une source, import de
 * fichier ou « pas de paroles »), sérialisés en JSON dans les préférences.
 */
object ManualChoices {
    const val MAX_ENTRIES = 500

    fun decode(raw: String?): Map<String, ManualChoice> {
        if (raw.isNullOrBlank()) return emptyMap()
        return try {
            val obj = JSONObject(raw)
            val out = LinkedHashMap<String, ManualChoice>()
            for (key in obj.keys()) {
                ManualChoice.fromId(obj.optString(key))?.let { out[key] = it }
            }
            out
        } catch (_: Exception) {
            emptyMap()
        }
    }

    fun encode(map: Map<String, ManualChoice>): String {
        val obj = JSONObject()
        for ((key, value) in map) obj.put(key, value.id)
        return obj.toString()
    }

    fun withChoice(map: Map<String, ManualChoice>, key: String, choice: ManualChoice?): Map<String, ManualChoice> {
        val next = LinkedHashMap(map)
        if (choice == null) next.remove(key) else next[key] = choice
        while (next.size > MAX_ENTRIES) {
            val first = next.keys.first()
            next.remove(first)
        }
        return next
    }
}
