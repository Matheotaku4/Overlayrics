package io.github.matheotaku4.overlayrics.media

/** Vue minimale d'une session média active, pour la sélection (testable sur JVM). */
data class SessionCandidate(val id: String, val playing: Boolean, val hasMetadata: Boolean)

/**
 * Choix de la session média suivie : celle qui joue, sinon celle déjà suivie,
 * sinon la première qui expose un morceau.
 */
object SessionPicker {
    fun pick(candidates: List<SessionCandidate>, currentId: String?): SessionCandidate? {
        if (candidates.isEmpty()) return null
        val current = candidates.firstOrNull { it.id == currentId }
        if (current != null && current.playing) return current
        candidates.firstOrNull { it.playing && it.hasMetadata }?.let { return it }
        if (current != null && current.hasMetadata) return current
        return candidates.firstOrNull { it.hasMetadata }
    }
}
