package io.github.matheotaku4.overlayrics.overlay

import io.github.matheotaku4.overlayrics.data.OverlayAnchor
import kotlin.math.roundToInt

/** Géométrie de la fenêtre d'overlay : ancrage vertical, largeur, centrage. */
object OverlayGeometry {
    fun resolveTop(
        screenHeightPx: Int,
        viewHeightPx: Int,
        anchor: OverlayAnchor,
        topMarginPx: Int,
        bottomMarginPx: Int,
    ): Int = when (anchor) {
        OverlayAnchor.TOP -> topMarginPx
        OverlayAnchor.CENTER -> ((screenHeightPx - viewHeightPx) / 2f).roundToInt()
        OverlayAnchor.BOTTOM -> screenHeightPx - viewHeightPx - bottomMarginPx
    }.coerceAtLeast(0)

    fun resolveWidth(screenWidthPx: Int, sideMarginPx: Int, maxWidthPx: Int): Int =
        minOf(screenWidthPx - 2 * sideMarginPx, maxWidthPx).coerceAtLeast(1)

    fun resolveLeft(screenWidthPx: Int, widthPx: Int): Int =
        ((screenWidthPx - widthPx) / 2f).roundToInt().coerceAtLeast(0)
}
