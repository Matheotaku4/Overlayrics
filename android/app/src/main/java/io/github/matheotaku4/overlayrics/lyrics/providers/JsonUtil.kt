package io.github.matheotaku4.overlayrics.lyrics.providers

import org.json.JSONObject

/** Chaîne d'un objet JSON ; `null` ou clé absente donnent une chaîne vide. */
internal fun JSONObject.str(key: String): String =
    if (!has(key) || isNull(key)) "" else optString(key, "")

/** Nombre strictement positif d'un objet JSON, ou null (absent, nul, NaN, <= 0). */
internal fun JSONObject.positiveDouble(key: String): Double? {
    if (!has(key) || isNull(key)) return null
    val value = optDouble(key, Double.NaN)
    return if (value.isFinite() && value > 0.0) value else null
}
