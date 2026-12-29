package io.github.matheotaku4.overlayrics.overlay

import android.content.Context
import android.graphics.PixelFormat
import android.graphics.Point
import android.os.Build
import android.view.Gravity
import android.view.View
import android.view.WindowManager
import io.github.matheotaku4.overlayrics.data.OverlaySettings
import kotlin.math.roundToInt

/**
 * Fenêtre système de l'overlay : ajout, mise à jour (taille, position,
 * ancrage) et retrait. La fenêtre ne prend jamais le focus et ne reçoit
 * aucun toucher (`FLAG_NOT_FOCUSABLE | FLAG_NOT_TOUCHABLE`).
 */
class OverlayWindow(private val context: Context) {
    private val windowManager = context.getSystemService(WindowManager::class.java)
    private val density = context.resources.displayMetrics.density
    private var view: View? = null
    private var params: WindowManager.LayoutParams? = null

    val isAttached: Boolean get() = view != null

    /** Ajoute la vue ; false si le système refuse la fenêtre (autorisation retirée…). */
    fun show(target: View): Boolean {
        if (view != null) return true
        val layoutParams = WindowManager.LayoutParams().apply {
            type = WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY
            flags = WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE or
                WindowManager.LayoutParams.FLAG_NOT_TOUCHABLE
            format = PixelFormat.TRANSLUCENT
            gravity = Gravity.TOP or Gravity.START
        }
        return try {
            windowManager.addView(target, layoutParams)
            view = target
            params = layoutParams
            true
        } catch (_: Exception) {
            false
        }
    }

    fun hide() {
        val target = view ?: return
        try {
            windowManager.removeView(target)
        } catch (_: Exception) {
            // Déjà retirée par le système.
        }
        view = null
        params = null
    }

    /** Recalcule largeur, hauteur, centrage et position verticale selon l'ancrage. */
    fun update(settings: OverlaySettings, heightPx: Int) {
        val layoutParams = params ?: return
        val screen = screenSize()
        val widthPx = OverlayGeometry.resolveWidth(
            screenWidthPx = screen.x,
            sideMarginPx = dp(12f).roundToInt(),
            maxWidthPx = dp(640f).roundToInt(),
        )
        layoutParams.width = widthPx
        layoutParams.height = heightPx
        layoutParams.x = OverlayGeometry.resolveLeft(screen.x, widthPx)
        layoutParams.y = OverlayGeometry.resolveTop(
            screenHeightPx = screen.y,
            viewHeightPx = heightPx,
            anchor = settings.anchor,
            topMarginPx = dp(72f).roundToInt(),
            bottomMarginPx = dp(96f).roundToInt(),
        )
        try {
            windowManager.updateViewLayout(view, layoutParams)
        } catch (_: IllegalArgumentException) {
            // Vue retirée juste avant.
        }
    }

    private fun screenSize(): Point = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
        val bounds = windowManager.currentWindowMetrics.bounds
        Point(bounds.width(), bounds.height())
    } else {
        val metrics = context.resources.displayMetrics
        Point(metrics.widthPixels, metrics.heightPixels)
    }

    private fun dp(value: Float): Float = value * density
}
