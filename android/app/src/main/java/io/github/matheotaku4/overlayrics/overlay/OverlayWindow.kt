package io.github.matheotaku4.overlayrics.overlay

import android.content.Context
import android.graphics.PixelFormat
import android.graphics.Point
import android.os.Build
import android.view.Gravity
import android.view.View
import android.view.WindowManager
import io.github.matheotaku4.overlayrics.data.OverlaySettings

/**
 * Fenêtre système de l'overlay : ajout, mise à jour (taille, position,
 * édition) et retrait. Hors mode édition, la fenêtre ne prend jamais le focus
 * et ne reçoit aucun toucher (`FLAG_NOT_FOCUSABLE | FLAG_NOT_TOUCHABLE`) ;
 * en mode édition elle devient tactile pour déplacer, redimensionner et
 * pincer la taille du texte.
 */
class OverlayWindow(private val context: Context) {
    private val windowManager = context.getSystemService(WindowManager::class.java)
    private val density = context.resources.displayMetrics.density
    private var view: View? = null
    private var params: WindowManager.LayoutParams? = null
    private var lastLeft = 0
    private var lastTop = 0
    private var lastWidth = 0
    private var lastHeight = 0

    val isAttached: Boolean get() = view != null

    val position: Pair<Int, Int> get() = lastLeft to lastTop
    val size: Pair<Int, Int> get() = lastWidth to lastHeight
    val densityValue: Float get() = density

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

    /** Recalcule taille, position et drapeaux tactiles selon les réglages. */
    fun update(settings: OverlaySettings, widthPx: Int, heightPx: Int) {
        val layoutParams = params ?: return
        val screen = screenSize()
        val (x, y) = OverlayGeometry.resolve(settings, screen.x, screen.y, widthPx, heightPx)
        layoutParams.width = widthPx
        layoutParams.height = heightPx
        layoutParams.x = x
        layoutParams.y = y
        layoutParams.flags = if (settings.editMode) {
            WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE
        } else {
            WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE or WindowManager.LayoutParams.FLAG_NOT_TOUCHABLE
        }
        lastLeft = x
        lastTop = y
        lastWidth = widthPx
        lastHeight = heightPx
        try {
            windowManager.updateViewLayout(view, layoutParams)
        } catch (_: IllegalArgumentException) {
            // Vue retirée juste avant.
        }
    }

    /** Applique un déplacement en pixels (mode édition) et renvoie la position réellement posée. */
    fun moveTo(x: Int, y: Int, widthPx: Int, heightPx: Int): Pair<Int, Int> {
        val layoutParams = params ?: return lastLeft to lastTop
        val screen = screenSize()
        val cx = x.coerceIn(0, (screen.x - widthPx).coerceAtLeast(0))
        val cy = y.coerceIn(0, (screen.y - heightPx).coerceAtLeast(0))
        layoutParams.x = cx
        layoutParams.y = cy
        lastLeft = cx
        lastTop = cy
        try {
            windowManager.updateViewLayout(view, layoutParams)
        } catch (_: IllegalArgumentException) {
            // Vue retirée juste avant.
        }
        return cx to cy
    }

    fun screenSize(): Point = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
        val bounds = windowManager.currentWindowMetrics.bounds
        Point(bounds.width(), bounds.height())
    } else {
        val metrics = context.resources.displayMetrics
        Point(metrics.widthPixels, metrics.heightPixels)
    }
}
