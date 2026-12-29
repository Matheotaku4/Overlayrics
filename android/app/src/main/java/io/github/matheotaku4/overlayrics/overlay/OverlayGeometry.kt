package io.github.matheotaku4.overlayrics.overlay

import io.github.matheotaku4.overlayrics.data.OverlayPosition
import io.github.matheotaku4.overlayrics.data.OverlaySettings
import kotlin.math.max

/**
 * Géométrie de la fenêtre d'overlay : 10 positions préréglées (comme les
 * préréglages de position du bureau) ou position personnalisée en fractions,
 * avec les marges horizontales (36) et verticales (72) exprimées en pixels
 * logiques puis mises à l'échelle de la largeur de la fenêtre.
 */
object OverlayGeometry {
    /** Position (x, y) de la fenêtre dans l'écran, en pixels. */
    fun resolve(settings: OverlaySettings, screenW: Int, screenH: Int, viewW: Int, viewH: Int): Pair<Int, Int> {
        val style = settings.style
        val s = if (style.defaultWidth() > 0f) (viewW / style.defaultWidth()).coerceAtLeast(0.05f) else 1f
        val mX = settings.marginX * s
        val mY = settings.marginY * s
        val freeX = (screenW - viewW).toFloat()
        val freeY = (screenH - viewH).toFloat()
        fun horizontal(fraction: Float): Float = when (fraction) {
            0f -> mX
            0.5f -> freeX / 2f
            1f -> freeX - mX
            else -> 0.5f
        }
        val (fx, fy) = when (settings.position) {
            OverlayPosition.TOP_LEFT -> 0f to 0f
            OverlayPosition.TOP_CENTER -> 0.5f to 0f
            OverlayPosition.TOP_RIGHT -> 1f to 0f
            OverlayPosition.CENTER_LEFT -> 0f to 0.5f
            OverlayPosition.CENTER -> 0.5f to 0.5f
            OverlayPosition.CENTER_RIGHT -> 1f to 0.5f
            OverlayPosition.BOTTOM_LEFT -> 0f to 1f
            OverlayPosition.BOTTOM_CENTER -> 0.5f to 1f
            OverlayPosition.BOTTOM_RIGHT -> 1f to 1f
            OverlayPosition.CUSTOM -> -1f to -1f
        }
        val rawX: Float
        val rawY: Float
        if (fx >= 0f) {
            rawX = horizontal(fx)
            rawY = when (fy) {
                0f -> mY
                0.5f -> freeY / 2f
                else -> freeY - mY
            }
        } else {
            val spanX = freeX - 2f * mX
            val spanY = freeY - 2f * mY
            rawX = if (spanX > 0f) mX + settings.customXFraction * spanX else settings.customXFraction * freeX
            rawY = if (spanY > 0f) mY + settings.customYFraction * spanY else settings.customYFraction * freeY
        }
        val x = rawX.coerceIn(0f, max(0f, freeX))
        val y = rawY.coerceIn(0f, max(0f, freeY))
        return x.toInt() to y.toInt()
    }

    /** Convertit une position en pixels en fractions personnalisées (0..1). */
    fun fractionsFrom(
        settings: OverlaySettings,
        screenW: Int,
        screenH: Int,
        viewW: Int,
        viewH: Int,
        x: Int,
        y: Int,
    ): Pair<Float, Float> {
        val style = settings.style
        val s = if (style.defaultWidth() > 0f) (viewW / style.defaultWidth()).coerceAtLeast(0.05f) else 1f
        val mX = settings.marginX * s
        val mY = settings.marginY * s
        val freeX = (screenW - viewW).toFloat()
        val freeY = (screenH - viewH).toFloat()
        val spanX = freeX - 2f * mX
        val spanY = freeY - 2f * mY
        val fx = if (spanX > 0f) (x - mX) / spanX else if (freeX > 0f) x / freeX else 0.5f
        val fy = if (spanY > 0f) (y - mY) / spanY else if (freeY > 0f) y / freeY else 0.5f
        return fx.coerceIn(0f, 1f) to fy.coerceIn(0f, 1f)
    }
}
