package io.github.matheotaku4.overlayrics.data

/** Styles d'affichage de l'overlay Android (adaptés d'Overlayrics bureau). */
enum class OverlayStyle(val id: String, val label: String) {
    KARAOKE("karaoke", "Karaoké"),
    SCROLL("scroll", "Défilement");

    companion object {
        fun fromId(id: String?): OverlayStyle = entries.firstOrNull { it.id == id } ?: KARAOKE
    }
}

/** Position verticale de l'overlay sur l'écran. */
enum class OverlayAnchor(val id: String, val label: String) {
    TOP("top", "Haut"),
    CENTER("center", "Centre"),
    BOTTOM("bottom", "Bas");

    companion object {
        fun fromId(id: String?): OverlayAnchor = entries.firstOrNull { it.id == id } ?: BOTTOM
    }
}

/** Réglages de l'overlay, avec valeurs par défaut et bornes. */
data class OverlaySettings(
    val style: OverlayStyle = OverlayStyle.KARAOKE,
    val anchor: OverlayAnchor = OverlayAnchor.BOTTOM,
    val fontSizeSp: Float = DEFAULT_FONT_SP,
    val opacity: Float = 0.97f,
    val backgroundOpacity: Float = 0.42f,
    val showCredit: Boolean = true,
    val showInstrumental: Boolean = true,
    val reduceMotion: Boolean = false,
    val hideOnPause: Boolean = false,
    val offsetMs: Int = 0,
) {
    fun clamped(): OverlaySettings = copy(
        fontSizeSp = fontSizeSp.takeIf { it.isFinite() }
            ?.coerceIn(MIN_FONT_SP, MAX_FONT_SP) ?: DEFAULT_FONT_SP,
        opacity = opacity.takeIf { it.isFinite() }?.coerceIn(MIN_OPACITY, 1f) ?: 0.97f,
        backgroundOpacity = backgroundOpacity.takeIf { it.isFinite() }
            ?.coerceIn(0f, MAX_BACKGROUND) ?: 0.42f,
        offsetMs = offsetMs.coerceIn(MIN_OFFSET_MS, MAX_OFFSET_MS),
    )

    companion object {
        const val DEFAULT_FONT_SP = 22f
        const val MIN_FONT_SP = 16f
        const val MAX_FONT_SP = 40f
        const val MIN_OPACITY = 0.3f
        const val MAX_BACKGROUND = 0.9f
        const val MIN_OFFSET_MS = -2000
        const val MAX_OFFSET_MS = 2000
        const val OFFSET_STEP_MS = 50
    }
}
