package io.github.matheotaku4.overlayrics.lyrics

import io.github.matheotaku4.overlayrics.data.SourceSettings
import io.github.matheotaku4.overlayrics.lyrics.providers.BetterLyricsProvider
import io.github.matheotaku4.overlayrics.lyrics.providers.FetchedLyrics
import io.github.matheotaku4.overlayrics.lyrics.providers.LrclibProvider
import io.github.matheotaku4.overlayrics.lyrics.providers.LrcredProvider
import io.github.matheotaku4.overlayrics.lyrics.providers.LyricsCandidate
import io.github.matheotaku4.overlayrics.lyrics.providers.LyricsPlusProvider
import io.github.matheotaku4.overlayrics.lyrics.providers.LyricsProvider
import io.github.matheotaku4.overlayrics.lyrics.providers.UnisonProvider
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

/** Candidats de la recherche manuelle et erreurs éventuelles des sources. */
data class CandidateSearch(
    val candidates: List<LyricsCandidate>,
    val errors: List<String>,
)

/**
 * Orchestre cache disque et fournisseurs (Better Lyrics API, Unison, LRCLIB,
 * YouLyPlus, lrc.red) comme le bureau : chaque source activée est essayée dans
 * l'ordre configuré, un résultat n'est retenu que si le morceau correspond
 * (titre, artiste, durée), et le meilleur est choisi par précision de
 * synchronisation puis par score puis par ordre de priorité. Une erreur réseau
 * sur une source n'empêche pas d'essayer les suivantes.
 *
 * Le cache manuel (`manual/<clé>.json`) garde le choix de l'utilisateur ou un
 * fichier importé ; il est distinct du cache automatique.
 */
class LyricsRepository(
    private val cacheDir: File,
    private val http: HttpFetcher,
    private val appVersion: String,
) {
    private data class Ranked(val priority: Int, val fetched: FetchedLyrics, val score: Float)

    /** Charge les paroles d'un morceau : cache automatique puis sources activées. */
    fun load(track: TrackInfo, sources: SourceSettings = SourceSettings()): LyricsResult {
        val file = autoFile(track)
        readCache(file)?.let { return LyricsResult.Found(it, cached = true) }

        val ranked = ArrayList<Ranked>()
        val errors = ArrayList<String>()
        for ((priority, id) in sources.enabled().withIndex()) {
            val provider = provider(id, sources) ?: continue
            val fetched = try {
                provider.auto(track)
            } catch (e: Exception) {
                errors.add(errorMessage(e))
                continue
            } ?: continue
            val doc = fetched.doc
            if (doc.lines.isEmpty() && !doc.instrumentalOnly) continue
            val candidate = fetched.candidate
            val score = if (candidate != null) {
                val match = TextMatch.matchScore(track, candidate.title, candidate.artist, candidate.durationMs)
                if (!match.valid) continue
                match.total
            } else {
                1.0f
            }
            ranked.add(Ranked(priority, fetched, score))
        }
        if (ranked.isNotEmpty()) {
            val best = ranked.sortedWith(
                compareByDescending<Ranked> { it.fetched.doc.sync.rank }
                    .thenByDescending { it.score }
                    .thenBy { it.priority },
            ).first()
            writeCache(file, best.fetched.doc)
            return LyricsResult.Found(best.fetched.doc, cached = false)
        }
        if (errors.isNotEmpty()) return LyricsResult.Failed(errors.first())
        return LyricsResult.NotFound
    }

    /** Paroles choisies manuellement ou importées pour ce morceau, si elles existent. */
    fun loadManual(track: TrackInfo): LyricsResult? {
        val doc = readCache(manualFile(track)) ?: return null
        return LyricsResult.Found(doc, cached = true)
    }

    /** Enregistre un choix manuel ou un import pour ce morceau. */
    fun saveManual(track: TrackInfo, doc: LyricsDoc) {
        writeCache(manualFile(track), doc)
    }

    /** Oublie le choix manuel de ce morceau (retour à la recherche automatique). */
    fun clearManual(track: TrackInfo) {
        try {
            manualFile(track).delete()
        } catch (_: Exception) {
            // Déjà absent.
        }
    }

    /** Recherche manuelle sur toutes les sources activées. */
    fun search(track: TrackInfo, query: String, sources: SourceSettings): CandidateSearch {
        val out = ArrayList<LyricsCandidate>()
        val errors = ArrayList<String>()
        for (id in sources.enabled()) {
            val provider = provider(id, sources) ?: continue
            val list = try {
                provider.search(query, track)
            } catch (e: Exception) {
                errors.add(errorMessage(e))
                continue
            }
            for (candidate in list) {
                val match = TextMatch.matchScore(track, candidate.title, candidate.artist, candidate.durationMs)
                val score = if (match.valid) match.total else match.total * 0.5f
                out.add(candidate.copy(score = score))
            }
        }
        out.sortWith(
            compareByDescending<LyricsCandidate> { it.score }
                .thenByDescending { it.sync.rank },
        )
        return CandidateSearch(out, errors)
    }

    /** Récupère les paroles d'un candidat, les enregistre comme choix manuel et les renvoie. */
    fun fetchCandidate(track: TrackInfo, candidate: LyricsCandidate, sources: SourceSettings): LyricsResult {
        val provider = provider(candidate.source, sources)
            ?: return LyricsResult.Failed("source inconnue : ${candidate.source}")
        val ref = candidate.fetch
            ?: return LyricsResult.Failed("candidat incomplet (référence de récupération absente)")
        return try {
            val fetched = provider.fetch(ref)
            val doc = fetched.doc
            if (doc.lines.isEmpty() && !doc.instrumentalOnly) {
                LyricsResult.Failed("ce candidat ne contient pas de paroles")
            } else {
                saveManual(track, doc)
                LyricsResult.Found(doc, cached = false)
            }
        } catch (e: Exception) {
            LyricsResult.Failed(errorMessage(e))
        }
    }

    /** Analyse un fichier importé (LRC, LRC enrichi, TTML ou texte) et le mémorise. */
    fun importLyrics(track: TrackInfo, content: String, filename: String?): LyricsResult {
        return try {
            val parsed = Formats.detectAndParse(content, filename)
                ?: return LyricsResult.Failed("fichier illisible ou sans paroles")
            if (parsed.lines.isEmpty() && !parsed.instrumentalOnly) {
                return LyricsResult.Failed("fichier illisible ou sans paroles")
            }
            val doc = parsed.copy(
                sourceId = Formats.SOURCE_LOCAL_FILE,
                sourceLabel = Formats.LABEL_LOCAL_FILE,
            )
            saveManual(track, doc)
            LyricsResult.Found(doc, cached = false)
        } catch (_: Exception) {
            LyricsResult.Failed("fichier illisible ou sans paroles")
        }
    }

    /** Vide le cache automatique et le cache manuel ; retourne le nombre de fichiers supprimés. */
    fun clearCache(): Int = deleteRecursively(cacheDir, keepRoot = true)

    private fun deleteRecursively(dir: File, keepRoot: Boolean): Int {
        if (!dir.exists()) return 0
        var count = 0
        val children = dir.listFiles() ?: return 0
        for (child in children) {
            if (child.isDirectory) {
                count += deleteRecursively(child, keepRoot = false)
                if (!keepRoot) child.delete()
            } else {
                if (child.delete()) count++
            }
        }
        if (!keepRoot) dir.delete()
        return count
    }

    private fun provider(id: String, sources: SourceSettings): LyricsProvider? = when (id) {
        BetterLyricsProvider.SOURCE_ID -> BetterLyricsProvider(http, sources.betterLyricsApiKey)
        UnisonProvider.SOURCE_ID -> UnisonProvider(http)
        LrclibProvider.SOURCE_ID -> LrclibProvider(http)
        LyricsPlusProvider.SOURCE_ID -> LyricsPlusProvider(http)
        LrcredProvider.SOURCE_ID -> LrcredProvider(http, appVersion)
        else -> null
    }

    private fun errorMessage(e: Exception): String = when (e) {
        is ProviderException -> e.message ?: "erreur du fournisseur"
        is IOException -> "erreur réseau"
        is JSONException -> "réponse illisible"
        else -> e.message ?: "erreur inattendue"
    }

    private fun autoFile(track: TrackInfo): File = File(cacheDir, TextMatch.trackKey(track) + ".json")

    private fun manualFile(track: TrackInfo): File =
        File(File(cacheDir, MANUAL_DIR), TextMatch.trackKey(track) + ".json")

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
            file.parentFile?.mkdirs()
            val tmp = File(file.parentFile, file.name + ".tmp")
            tmp.writeText(LyricsCache.encode(doc))
            if (!tmp.renameTo(file)) {
                file.delete()
                if (!tmp.renameTo(file)) tmp.delete()
            }
        } catch (_: IOException) {
            // Cache facultatif : une écriture ratée ne casse pas l'affichage.
        }
    }

    companion object {
        const val MANUAL_DIR = "manual"
    }
}
