package io.github.matheotaku4.overlayrics.overlay

import io.github.matheotaku4.overlayrics.lyrics.SyncLevel
import io.github.matheotaku4.overlayrics.media.PlayerInfo
import kotlinx.coroutines.flow.MutableStateFlow

/** Morceau en cours tel que l'écran de réglages l'affiche. */
data class TrackUi(
    val title: String,
    val artist: String,
    val album: String,
    val playing: Boolean,
    val durationMs: Long?,
)

/** État de la recherche de paroles pour le morceau courant. */
sealed interface LyricsUiState {
    object Idle : LyricsUiState
    object Loading : LyricsUiState
    data class Ready(val source: String, val sync: SyncLevel, val cached: Boolean) : LyricsUiState
    object Instrumental : LyricsUiState
    object NotFound : LyricsUiState
    data class Error(val message: String) : LyricsUiState
}

/**
 * État partagé entre le service d'overlay et l'activité (même processus) :
 * l'écran de réglages observe le service sans passer par une base ni un binder.
 */
object OverlayState {
    val serviceRunning = MutableStateFlow(false)
    val nowPlaying = MutableStateFlow<TrackUi?>(null)
    val lyrics = MutableStateFlow<LyricsUiState>(LyricsUiState.Idle)
    /** Lecteurs média actifs (pour le choix du lecteur préféré). */
    val players = MutableStateFlow<List<PlayerInfo>>(emptyList())
    /** Lecteur suivi (paquet) : clé des décalages appris et du lecteur préféré. */
    val currentOutput = MutableStateFlow("")
}
