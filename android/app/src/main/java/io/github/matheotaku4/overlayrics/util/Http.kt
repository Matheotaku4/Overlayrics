package io.github.matheotaku4.overlayrics.util

import java.net.HttpURLConnection
import java.net.URL
import java.net.URLEncoder

/** Réponse HTTP minimale (statut + corps texte). */
data class HttpResult(val status: Int, val body: String)

/** Client HTTP injectable (les tests unitaires fournissent un faux client). */
interface HttpFetcher {
    fun get(url: String, headers: Map<String, String> = emptyMap()): HttpResult
}

/** Téléchargement binaire (pochettes) ; null en cas d'échec ou de réponse trop grosse. */
interface BinaryFetcher {
    fun getBytes(url: String, maxBytes: Int = 12 * 1024 * 1024): ByteArray?
}

/**
 * Client HTTP du projet : `HttpURLConnection` avec User-Agent identifiable,
 * délais courts et une seule nouvelle tentative sur `429` (en respectant
 * `Retry-After`, plafonné à 5 s).
 */
class UrlConnectionHttpFetcher(private val userAgent: String) : HttpFetcher, BinaryFetcher {
    override fun get(url: String, headers: Map<String, String>): HttpResult {
        var attempt = 0
        while (true) {
            val conn = (URL(url).openConnection() as HttpURLConnection).apply {
                connectTimeout = 6_000
                readTimeout = 8_000
                instanceFollowRedirects = true
                requestMethod = "GET"
                setRequestProperty("User-Agent", userAgent)
                setRequestProperty("Accept", "application/json, text/plain, */*")
                for ((key, value) in headers) setRequestProperty(key, value)
            }
            try {
                val status = conn.responseCode
                val stream = if (status in 200..299) conn.inputStream else conn.errorStream
                val body = stream?.bufferedReader(Charsets.UTF_8)?.use { it.readText() } ?: ""
                if (status == 429 && attempt == 0) {
                    val waitSeconds = (conn.getHeaderField("Retry-After")?.trim()?.toIntOrNull() ?: 2)
                        .coerceIn(0, 5)
                    Thread.sleep(waitSeconds * 1000L)
                    attempt++
                    continue
                }
                return HttpResult(status, body)
            } finally {
                conn.disconnect()
            }
        }
    }

    override fun getBytes(url: String, maxBytes: Int): ByteArray? {
        val conn = (URL(url).openConnection() as HttpURLConnection).apply {
            connectTimeout = 6_000
            readTimeout = 10_000
            instanceFollowRedirects = true
            requestMethod = "GET"
            setRequestProperty("User-Agent", userAgent)
            setRequestProperty("Accept", "image/*, */*")
        }
        return try {
            if (conn.responseCode !in 200..299) return null
            if (conn.contentLengthLong > maxBytes) return null
            val out = java.io.ByteArrayOutputStream()
            conn.inputStream.use { input ->
                val buf = ByteArray(16 * 1024)
                while (true) {
                    val n = input.read(buf)
                    if (n < 0) break
                    out.write(buf, 0, n)
                    if (out.size() > maxBytes) return null
                }
            }
            val bytes = out.toByteArray()
            if (bytes.isEmpty()) null else bytes
        } catch (_: Exception) {
            null
        } finally {
            conn.disconnect()
        }
    }
}

/** Construit une URL avec ses paramètres de requête encodés. */
fun buildUrl(base: String, params: Map<String, String>): String {
    if (params.isEmpty()) return base
    val query = params.entries.joinToString("&") { (key, value) ->
        "${URLEncoder.encode(key, "UTF-8")}=${URLEncoder.encode(value, "UTF-8")}"
    }
    return "$base?$query"
}
