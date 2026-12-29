package io.github.matheotaku4.overlayrics.overlay

import io.github.matheotaku4.overlayrics.data.OverlayStyle
import kotlin.math.roundToInt

/**
 * Hauteur de la fenêtre de l'overlay, partagée par le service et l'aperçu des
 * réglages : un seul endroit fixe les facteurs, l'aperçu et la fenêtre réelle
 * restent donc toujours de la même hauteur.
 */
object OverlayMetrics {
    private const val CONTENT_KARAOKE = 2.85f
    private const val CONTENT_SCROLL = 5.0f
    private const val CREDIT_FACTOR = 0.46f
    private const val VERTICAL_PADDING = 0.80f
    private const val EXTRA_DP = 4f

    fun contentFactor(style: OverlayStyle): Float = when (style) {
        OverlayStyle.KARAOKE -> CONTENT_KARAOKE
        OverlayStyle.SCROLL -> CONTENT_SCROLL
    }

    private fun factor(style: OverlayStyle, hasCredit: Boolean): Float =
        VERTICAL_PADDING + contentFactor(style) + if (hasCredit) CREDIT_FACTOR else 0f

    /** Hauteur en pixels pour une taille de texte en pixels (fenêtre réelle). */
    fun heightPx(fontSizePx: Float, style: OverlayStyle, hasCredit: Boolean, density: Float): Int =
        (fontSizePx * factor(style, hasCredit)).roundToInt() + (EXTRA_DP * density).roundToInt()

    /** Même hauteur en dp pour une taille de texte en sp (aperçu Compose). */
    fun heightDp(fontSizeSp: Float, style: OverlayStyle, hasCredit: Boolean, fontScale: Float): Float =
        fontSizeSp * fontScale * factor(style, hasCredit) + EXTRA_DP
}
