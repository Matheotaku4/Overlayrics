package io.github.matheotaku4.overlayrics.data

import org.json.JSONObject

/**
 * Apprentissage du décalage manuel par sortie audio, porté du bureau
 * (`OutputLearning` de `crates/core/src/cache.rs`) :
 *
 * - chaque changement manuel du décalage global pendant un morceau retient la
 *   valeur résultante comme échantillon du morceau pour la sortie utilisée ;
 *   un nouveau changement sur le même morceau remplace son échantillon ;
 * - la valeur apprise est la médiane des 3 à 5 derniers morceaux distincts, à
 *   condition qu'au moins 3 échantillons soient à ±150 ms de la médiane ;
 * - une médiane inférieure à 10 ms vaut zéro, le résultat est plafonné à ±500 ms.
 */
object OffsetLearning {
    const val MAX_TRACKS = 5
    const val MIN_TRACKS = 3
    const val COHERENCE_MS = 150
    const val MIN_MS = 10
    const val MAX_MS = 500
    const val MAX_SAMPLE_MS = 5_000

    data class Result(val valueMs: Int, val active: Boolean)

    /** Calcule la valeur apprise à partir des échantillons d'une sortie. */
    fun compute(samples: List<Int>): Result {
        if (samples.isEmpty()) return Result(0, false)
        val values = samples.sorted()
        val med = median(values)
        val coherent = values.count { kotlin.math.abs(it - med) <= COHERENCE_MS }
        if (coherent < MIN_TRACKS) return Result(0, false)
        val value = if (kotlin.math.abs(med) < MIN_MS) 0 else med.coerceIn(-MAX_MS, MAX_MS)
        return Result(value, true)
    }

    private fun median(sorted: List<Int>): Int {
        val n = sorted.size
        return if (n % 2 == 1) {
            sorted[n / 2]
        } else {
            ((sorted[n / 2 - 1] + sorted[n / 2]) / 2.0).toInt()
        }
    }

    /** Enregistre un échantillon (morceau → valeur) et retourne la valeur apprise de la sortie. */
    fun record(outputs: Map<String, Map<String, Int>>, output: String, track: String, valueMs: Int): Map<String, Map<String, Int>> {
        val out = output.trim()
        val tr = track.trim()
        if (out.isEmpty() || tr.isEmpty()) return outputs
        val next = LinkedHashMap<String, Map<String, Int>>()
        for ((k, v) in outputs) next[k] = LinkedHashMap(v)
        val entries = LinkedHashMap(next[out] ?: emptyMap())
        entries[tr] = valueMs.coerceIn(-MAX_SAMPLE_MS, MAX_SAMPLE_MS)
        while (entries.size > MAX_TRACKS) {
            entries.remove(entries.keys.first())
        }
        next[out] = entries
        return next
    }

    /** Retire l'échantillon d'un morceau (quand un décalage par morceau est posé). */
    fun removeTrack(outputs: Map<String, Map<String, Int>>, output: String, track: String): Map<String, Map<String, Int>> {
        val out = output.trim()
        val tr = track.trim()
        if (out.isEmpty() || tr.isEmpty()) return outputs
        val entries = outputs[out] ?: return outputs
        if (!entries.containsKey(tr)) return outputs
        val next = LinkedHashMap<String, Map<String, Int>>()
        for ((k, v) in outputs) next[k] = LinkedHashMap(v)
        val list = LinkedHashMap(entries)
        list.remove(tr)
        if (list.isEmpty()) next.remove(out) else next[out] = list
        return next
    }

    fun learnedValue(outputs: Map<String, Map<String, Int>>, output: String): Int? {
        val samples = outputs[output.trim()]?.values?.toList() ?: return null
        val result = compute(samples)
        return if (result.active) result.valueMs else null
    }

    fun trackCount(outputs: Map<String, Map<String, Int>>, output: String): Int =
        outputs[output.trim()]?.size ?: 0

    fun decode(raw: String?): Map<String, Map<String, Int>> {
        if (raw.isNullOrBlank()) return emptyMap()
        return try {
            val obj = JSONObject(raw)
            val out = LinkedHashMap<String, Map<String, Int>>()
            for (output in obj.keys()) {
                val entriesObj = obj.optJSONObject(output) ?: continue
                val entries = LinkedHashMap<String, Int>()
                for (track in entriesObj.keys()) entries[track] = entriesObj.optInt(track, 0)
                if (entries.isNotEmpty()) out[output] = entries
            }
            out
        } catch (_: Exception) {
            emptyMap()
        }
    }

    fun encode(outputs: Map<String, Map<String, Int>>): String {
        val obj = JSONObject()
        for ((output, entries) in outputs) {
            if (entries.isEmpty()) continue
            val o = JSONObject()
            for ((track, value) in entries) o.put(track, value)
            obj.put(output, o)
        }
        return obj.toString()
    }
}
