package io.github.matheotaku4.overlayrics.media

/** Vue minimale d'une session média active, pour la sélection (testable sur JVM). */
data class SessionCandidate(
    val id: String,
    val playing: Boolean,
    val hasMetadata: Boolean,
    val packageName: String = "",
)

/**
 * Choix de la session média suivie : le lecteur préféré s'il expose un
 * morceau (et qu'aucun autre ne joue, ou qu'il joue lui-même), sinon celle qui
 * joue, sinon celle déjà suivie, sinon la première qui expose un morceau.
 */
object SessionPicker {
    fun pick(
        candidates: List<SessionCandidate>,
        currentId: String?,
        preferredPlayer: String? = null,
    ): SessionCandidate? {
        if (candidates.isEmpty()) return null
        val preferred = preferredPlayer?.trim().orEmpty()
        if (preferred.isNotEmpty()) {
            val match = candidates.firstOrNull { it.id == preferred || it.packageName == preferred }
            if (match != null && match.hasMetadata) {
                val otherPlaying = candidates.any { it.playing && it.hasMetadata && it.id != match.id }
                if (match.playing || !otherPlaying) return match
            }
        }
        val current = candidates.firstOrNull { it.id == currentId }
        if (current != null && current.playing) return current
        candidates.firstOrNull { it.playing && it.hasMetadata }?.let { return it }
        if (current != null && current.hasMetadata) return current
        return candidates.firstOrNull { it.hasMetadata }
    }
}
