package io.github.matheotaku4.overlayrics.lyrics

import io.github.matheotaku4.overlayrics.lyrics.providers.LrclibProvider
import io.github.matheotaku4.overlayrics.lyrics.providers.LrcredProvider
import io.github.matheotaku4.overlayrics.media.TrackInfo
import io.github.matheotaku4.overlayrics.util.HttpFetcher
import java.io.File
import java.io.IOException
import org.json.JSONException

/** Résultat d'une recherche de paroles. */
sealed interface LyricsResult {
    data class Found(val doc: LyricsDoc, val cached: Boolean) : LyricsResult
    data object NotFound : LyricsResult
    data class Failed(val message: String) : LyricsResult
}

/**
 * Orchestre cache disque et fournisseurs : cache d'abord, puis LRCLIB, puis
 * lrc.red. Une erreur réseau sur un fournisseur n'empêche pas d'essayer le
 * suivant ; si aucun n'a pu répondre, le résultat est `Failed`.
 */
class LyricsRepository(private val cacheDir: File, http: HttpFetcher, appVersion: String) {
    private val lrclib = LrclibProvider(http)
    private val lrcred = LrcredProvider(http, appVersion)

    fun load(track: TrackInfo): LyricsResult {
        val file = File(cacheDir, TextMatch.trackKey(track) + ".json")
        readCache(file)?.let { return LyricsResult.Found(it, cached = true) }

        var networkError: String? = null
        try {
            lrclib.auto(track)?.let { doc ->
                writeCache(file, doc)
                return LyricsResult.Found(doc, cached = false)
            }
        } catch (e: ProviderException) {
            networkError = e.message
        } catch (_: IOException) {
            networkError = "erreur réseau"
        } catch (e: JSONException) {
            networkError = "réponse illisible"
        }
        try {
            lrcred.auto(track)?.let { doc ->
                writeCache(file, doc)
                return LyricsResult.Found(doc, cached = false)
            }
        } catch (e: ProviderException) {
            if (networkError == null) networkError = e.message
        } catch (_: IOException) {
            if (networkError == null) networkError = "erreur réseau"
        } catch (e: JSONException) {
            if (networkError == null) networkError = "réponse illisible"
        }
        return if (networkError != null) LyricsResult.Failed(networkError) else LyricsResult.NotFound
    }

    fun clearCache() {
        try {
            cacheDir.listFiles()?.forEach { it.delete() }
        } catch (_: Exception) {
            // Cache disque absent ou non lisible : rien à vider.
        }
    }

    private fun readCache(file: File): LyricsDoc? {
        if (!file.isFile) return null
        return try {
            LyricsCache.decode(file.readText())
        } catch (_: IOException) {
            null
        }
    }

    private fun writeCache(file: File, doc: LyricsDoc) {
        try {
            cacheDir.mkdirs()
            val tmp = File(cacheDir, file.name + ".tmp")
            tmp.writeText(LyricsCache.encode(doc))
            if (!tmp.renameTo(file)) tmp.delete()
        } catch (_: IOException) {
            // Cache facultatif : une écriture ratée ne casse pas l'affichage.
        }
    }
}
