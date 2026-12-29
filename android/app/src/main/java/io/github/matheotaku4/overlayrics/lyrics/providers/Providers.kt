package io.github.matheotaku4.overlayrics.lyrics.providers

import io.github.matheotaku4.overlayrics.lyrics.LyricsDoc
import io.github.matheotaku4.overlayrics.lyrics.SyncLevel

/**
 * Référence de récupération d'un candidat : tout ce qu'il faut pour redemander
 * les paroles d'un résultat précis (identifiant ou signature du morceau).
 */
sealed interface FetchRef {
    data class Lrclib(val id: Long? = null, val track: String? = null, val artist: String? = null, val album: String? = null, val durationSec: Long? = null) : FetchRef
    data class Lrcred(val isrc: String) : FetchRef
    data class BetterLyrics(val song: String, val artist: String, val album: String, val durationSec: Long) : FetchRef
    data class Unison(
        val videoId: String? = null,
        val numericId: Long? = null,
        val song: String,
        val artist: String,
        val album: String,
        val durationSec: Long? = null,
    ) : FetchRef
    data class YouLyPlus(val title: String, val artist: String, val album: String, val durationSec: Long) : FetchRef
}

/** Un candidat de paroles proposé par un fournisseur (recherche manuelle ou auto). */
data class LyricsCandidate(
    val source: String,
    val sourceLabel: String,
    val id: String,
    val title: String,
    val artist: String,
    val album: String = "",
    val durationMs: Long? = null,
    val sync: SyncLevel = SyncLevel.PLAIN,
    val formatLabel: String = "",
    val preview: String = "",
    val score: Float = 0f,
    val fetch: FetchRef? = null,
)

/** Paroles récupérées avec le candidat qui les décrit. */
data class FetchedLyrics(
    val doc: LyricsDoc,
    val candidate: LyricsCandidate? = null,
)

/** Fournisseur de paroles : recherche automatique, recherche manuelle et récupération par référence. */
interface LyricsProvider {
    val id: String
    val label: String

    /** Recherche automatique pour le morceau joué ; null si rien de valable. */
    fun auto(track: io.github.matheotaku4.overlayrics.media.TrackInfo): FetchedLyrics?

    /** Recherche manuelle (liste de candidats). */
    fun search(query: String, hint: io.github.matheotaku4.overlayrics.media.TrackInfo?): List<LyricsCandidate>

    /** Récupère les paroles décrites par [ref]. */
    fun fetch(ref: FetchRef): FetchedLyrics
}
