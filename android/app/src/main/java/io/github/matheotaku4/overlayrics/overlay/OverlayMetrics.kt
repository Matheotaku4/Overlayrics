package io.github.matheotaku4.overlayrics.overlay

import io.github.matheotaku4.overlayrics.data.OverlaySettings
import kotlin.math.min
import kotlin.math.roundToInt

/**
 * Taille de la fenêtre d'overlay, partagée par le service, la fenêtre et
 * l'aperçu des réglages. Par défaut la fenêtre garde les proportions du style
 * bureau (920×200 Karaoké, 760×440 Défilement, 660×580 Panneau) et une largeur
 * de `min(écran − 24 dp, 640 dp)` ; le mode édition peut fixer largeur et
 * hauteur en dp.
 */
object OverlayMetrics {
    const val SIDE_MARGIN_DP = 12f
    const val MAX_WIDTH_DP = 640f

    fun widthPx(settings: OverlaySettings, screenWidthPx: Int, density: Float): Int {
        val auto = min(
            screenWidthPx - (2f * SIDE_MARGIN_DP * density).roundToInt(),
            (MAX_WIDTH_DP * density).roundToInt(),
        ).coerceAtLeast(1)
        val custom = settings.widthDp?.let { (it * density).roundToInt().coerceIn(1, screenWidthPx.coerceAtLeast(1)) }
        return custom ?: auto
    }

    fun heightPx(settings: OverlaySettings, widthPx: Int, density: Float): Int {
        settings.heightDp?.let { return (it * density).roundToInt().coerceAtLeast(1) }
        val style = settings.style
        return (widthPx * style.defaultHeight() / style.defaultWidth()).roundToInt().coerceAtLeast(1)
    }

    /** Hauteur de l'aperçu en dp pour une largeur d'aperçu donnée. */
    fun previewHeightDp(settings: OverlaySettings, previewWidthDp: Float): Float {
        settings.heightDp?.let { return it }
        val style = settings.style
        return previewWidthDp * style.defaultHeight() / style.defaultWidth()
    }
}
