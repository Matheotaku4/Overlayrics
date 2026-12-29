package io.github.matheotaku4.overlayrics.media

/** Morceau tel qu'exposé par le lecteur média (MediaSession). */
data class TrackInfo(
    val title: String,
    val artist: String,
    val album: String = "",
    val durationMs: Long? = null,
) {
    val hasMetadata: Boolean get() = title.isNotBlank() || artist.isNotBlank()
    val identity: String get() = listOf(title, artist, album, durationMs?.toString() ?: "").joinToString("\u0001")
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
    val playerPackage: String = "",
    /** URI de la pochette annoncée par le lecteur (http(s), content:// ou file://). */
    val artUri: String? = null,
    /** Pochette embarquée dans les métadonnées du lecteur. */
    val artBytes: ByteArray? = null,
) {
    /** Égalité sans les octets de pochette (comparaison d'état du lecteur). */
    fun sameState(other: NowPlaying?): Boolean {
        if (other == null) return false
        return title == other.title &&
            artist == other.artist &&
            album == other.album &&
            durationMs == other.durationMs &&
            positionMs == other.positionMs &&
            playing == other.playing &&
            speed == other.speed &&
            playerPackage == other.playerPackage &&
            artUri == other.artUri
    }
}

/** Lecteur média actif, tel que proposé dans les réglages (« lecteur préféré »). */
data class PlayerInfo(
    val id: String,
    val label: String,
    val playing: Boolean,
    val hasMetadata: Boolean,
)
