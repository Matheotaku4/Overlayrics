package io.github.matheotaku4.overlayrics.media

/** Morceau tel qu'exposé par le lecteur média (MediaSession). */
data class TrackInfo(
    val title: String,
    val artist: String,
    val album: String = "",
    val durationMs: Long? = null,
) {
    val hasMetadata: Boolean get() = title.isNotBlank() || artist.isNotBlank()
    val identity: String get() = listOf(title, artist, album, durationMs?.toString() ?: "")
        .joinToString("\u0001")
}

/** État instantané d'un lecteur média, position déjà estimée à l'heure d'émission. */
data class NowPlaying(
    val title: String,
    val artist: String,
    val album: String,
    val durationMs: Long?,
    val positionMs: Long,
    val playing: Boolean,
    val speed: Float,
)
