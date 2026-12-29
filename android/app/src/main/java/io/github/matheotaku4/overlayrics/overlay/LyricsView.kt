package io.github.matheotaku4.overlayrics.overlay

import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.os.SystemClock
import android.util.TypedValue
import android.view.Choreographer
import android.view.View
import io.github.matheotaku4.overlayrics.data.OverlaySettings
import io.github.matheotaku4.overlayrics.data.OverlayStyle
import io.github.matheotaku4.overlayrics.lyrics.LyricLine
import io.github.matheotaku4.overlayrics.lyrics.LyricWord
import io.github.matheotaku4.overlayrics.lyrics.SyncLevel
import kotlin.math.abs
import kotlin.math.ceil
import kotlin.math.floor
import kotlin.math.roundToInt

/**
 * Vue de l'overlay : paroles blanches, balayage par mot, défilement fluide
 * et note ♪ des silences instrumentaux. Aucun minuteur : chaque image est
 * demandée par Choreographer tant que quelque chose bouge (lecture en cours
 * ou transition de défilement), puis la boucle s'arrête d'elle-même.
 *
 * Toute la logique d'état (index actif, défilement) est mise à jour dans
 * [step] sur le fil principal ; [onDraw] ne fait que dessiner.
 */
class LyricsView(context: Context) : View(context) {

    data class Snapshot(
        val items: List<DisplayItem>,
        val itemsVersion: Int,
        val positionMs: Long,
        val playing: Boolean,
        val style: OverlayStyle,
        val settings: OverlaySettings,
        val credit: String?,
        val sync: SyncLevel,
    )

    /** Source de l'état courant ; null = rien à afficher (overlay masqué). */
    var source: (() -> Snapshot?)? = null
        set(value) {
            field = value
            refresh()
        }

    private val density = resources.displayMetrics.density
    private val choreographer = Choreographer.getInstance()
    private val scroll = ScrollController()
    private val bgPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.FILL }

    private var attached = false
    private var looping = false
    private var shown = false
    private var needsFrame = false
    private var activeSlot = -1
    private var lastItemsVersion = -1
    private var lastItemsRef: List<DisplayItem>? = null
    private var lastStyle: OverlayStyle? = null
    private var lastSnapshot: Snapshot? = null
    private var cache: TextLayoutCache? = null
    private var cacheWidth = -1

    private val frameCallback = Choreographer.FrameCallback {
        looping = false
        if (!attached) return@FrameCallback
        step(SystemClock.elapsedRealtime())
        if (needsFrame) scheduleFrame()
    }

    /** Redemande une image après un changement d'état (lecteur, paroles, réglages). */
    fun refresh() {
        if (!attached) return
        step(SystemClock.elapsedRealtime())
        if (needsFrame) scheduleFrame()
    }

    fun release() {
        attached = false
        choreographer.removeFrameCallback(frameCallback)
        looping = false
    }

    override fun onAttachedToWindow() {
        super.onAttachedToWindow()
        attached = true
        refresh()
    }

    override fun onDetachedFromWindow() {
        attached = false
        choreographer.removeFrameCallback(frameCallback)
        looping = false
        super.onDetachedFromWindow()
    }

    override fun onSizeChanged(w: Int, h: Int, oldw: Int, oldh: Int) {
        super.onSizeChanged(w, h, oldw, oldh)
        if (w != oldw) refresh()
    }

    private fun scheduleFrame() {
        if (!attached || looping) return
        looping = true
        choreographer.postFrameCallback(frameCallback)
    }

    /** Hauteur de fenêtre souhaitée pour un style et une taille de texte donnés. */
    fun windowHeightPx(settings: OverlaySettings, style: OverlayStyle, credit: String?): Int =
        OverlayMetrics.heightPx(spToPx(settings.fontSizeSp), style, credit != null, density)

    override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
        val width = MeasureSpec.getSize(widthMeasureSpec)
        val height = if (MeasureSpec.getMode(heightMeasureSpec) == MeasureSpec.EXACTLY) {
            MeasureSpec.getSize(heightMeasureSpec)
        } else {
            val snap = lastSnapshot
            if (snap != null) {
                windowHeightPx(snap.settings, snap.style, snap.credit)
            } else {
                dp(140f).roundToInt()
            }
        }
        setMeasuredDimension(width, height)
    }

    private fun step(now: Long) {
        val snap = source?.invoke()
        lastSnapshot = snap
        if (snap == null || snap.items.isEmpty()) {
            shown = false
            needsFrame = false
            invalidate()
            return
        }
        shown = true
        val itemsChanged = snap.items !== lastItemsRef || snap.itemsVersion != lastItemsVersion
        val styleChanged = snap.style != lastStyle
        if (itemsChanged || styleChanged) {
            lastItemsRef = snap.items
            lastItemsVersion = snap.itemsVersion
            lastStyle = snap.style
            activeSlot = -1
            scroll.snapTo(0f)
        }

        val slot = DisplayList.indexAt(snap.items, snap.positionMs).coerceAtLeast(0)
        if (slot != activeSlot) {
            val target = slot.toFloat()
            val jump = activeSlot == -1 || itemsChanged || styleChanged ||
                abs(target - scroll.target) > 4f
            if (jump || snap.settings.reduceMotion) {
                scroll.snapTo(target)
            } else {
                scroll.animateTo(target, now)
            }
            activeSlot = slot
        } else if (snap.settings.reduceMotion &&
            (scroll.isAnimating(now) || scroll.target != slot.toFloat())
        ) {
            // Mouvement réduit activé pendant une transition : on saute à la cible.
            scroll.snapTo(slot.toFloat())
        }

        alpha = snap.settings.opacity.coerceIn(0f, 1f)
        needsFrame = snap.playing || scroll.isAnimating(now)
        invalidate()
    }

    override fun onDraw(canvas: Canvas) {
        val snap = lastSnapshot
        if (!shown || snap == null || snap.items.isEmpty()) return
        val w = width.toFloat()
        val h = height.toFloat()
        if (w <= 0f || h <= 0f) return
        val now = SystemClock.elapsedRealtime()

        val bgAlpha = (snap.settings.backgroundOpacity.coerceIn(0f, 1f) * 255f).roundToInt()
        if (bgAlpha > 0) {
            bgPaint.color = Color.argb(bgAlpha, 0, 0, 0)
            canvas.drawRoundRect(0f, 0f, w, h, dp(18f), dp(18f), bgPaint)
        }

        val fs = spToPx(snap.settings.fontSizeSp)
        val textWidth = (w - fs * 1.1f).roundToInt().coerceAtLeast(1)
        if (cache == null || cacheWidth != textWidth) {
            cache = TextLayoutCache(textWidth)
            cacheWidth = textWidth
        }
        val layoutCache = cache ?: return
        val paint = layoutCache.paint()
        paint.setShadowLayer(dp(3.5f).coerceAtLeast(1f), 0f, dp(1.2f), Color.argb(190, 0, 0, 0))

        val padV = fs * 0.40f
        val creditH = if (snap.credit != null) fs * 0.46f else 0f
        val contentTop = padV
        val contentBottom = h - padV - creditH
        val centerX = w / 2f

        when (snap.style) {
            OverlayStyle.KARAOKE -> drawKaraoke(canvas, paint, layoutCache, snap, fs, centerX, contentTop, contentBottom)
            OverlayStyle.SCROLL -> {
                val scrollValue = scroll.valueAt(now)
                drawScroll(canvas, paint, layoutCache, snap, fs, centerX, contentTop, contentBottom, scrollValue)
            }
        }

        snap.credit?.let { drawCredit(canvas, paint, it, w, h, fs) }
    }

    private fun drawKaraoke(
        canvas: Canvas,
        paint: Paint,
        cache: TextLayoutCache,
        snap: Snapshot,
        fs: Float,
        centerX: Float,
        contentTop: Float,
        contentBottom: Float,
    ) {
        val slot = activeSlot.coerceAtLeast(0)
        val item = snap.items.getOrNull(slot) ?: return
        when (item) {
            is NoteItem -> {
                val alphaValue = if (activeSlot >= 0) {
                    Pulse.alpha(snap.positionMs - item.startMs, snap.settings.reduceMotion)
                } else {
                    0.45f
                }
                drawNote(canvas, paint, fs * 1.1f, centerX, (contentTop + contentBottom) / 2f, alphaValue)
            }
            is LyricItem -> {
                val active = cache.lineLayout(slot, item.line, fs)
                val nextItem = snap.items.getOrNull(slot + 1) as? LyricItem
                val nextSize = fs * 0.62f
                val nextLayout = if (nextItem != null && active.rows.size <= 1) {
                    cache.lineLayout(slot + 1, nextItem.line, nextSize)
                } else {
                    null
                }
                val gap = fs * 0.26f
                val total = active.blockHeight + if (nextLayout != null) gap + nextLayout.blockHeight else 0f
                var y = contentTop + ((contentBottom - contentTop) - total) / 2f
                val lit = activeSlot >= 0
                drawLine(
                    canvas, paint, cache, snap, slot, item.line, fs, centerX, y,
                    baseAlpha = if (lit) 0.50f else 0.42f, lit = lit,
                )
                if (nextLayout != null && nextItem != null) {
                    y += active.blockHeight + gap
                    drawLine(
                        canvas, paint, cache, snap, slot + 1, nextItem.line, nextSize, centerX, y,
                        baseAlpha = 0.34f, lit = false,
                    )
                }
            }
        }
    }

    private fun drawScroll(
        canvas: Canvas,
        paint: Paint,
        cache: TextLayoutCache,
        snap: Snapshot,
        fs: Float,
        centerX: Float,
        contentTop: Float,
        contentBottom: Float,
        scrollValue: Float,
    ) {
        val activeSize = fs
        val inactiveSize = fs * 0.74f
        val slotHeight = inactiveSize * 1.30f
        val centerY = (contentTop + contentBottom) / 2f
        val slot = activeSlot.coerceAtLeast(0)

        val first = floor(scrollValue).toInt() - 2
        val last = ceil(scrollValue).toInt() + 2
        for (i in first..last) {
            if (i !in snap.items.indices || i == slot) continue
            val distance = abs(i - scrollValue)
            if (distance > 2.9f) continue
            val slotCenter = centerY + (i - scrollValue) * slotHeight
            val baseAlpha = (0.36f * (1f - 0.30f * (distance / 2.9f))).coerceIn(0.16f, 0.38f)
            when (val item = snap.items[i]) {
                is NoteItem -> drawNote(
                    canvas, paint, inactiveSize * 1.05f, centerX, slotCenter, baseAlpha * 1.7f,
                )
                is LyricItem -> {
                    val layout = cache.lineLayout(i, item.line, inactiveSize)
                    drawLine(
                        canvas, paint, cache, snap, i, item.line, inactiveSize, centerX,
                        slotCenter - layout.blockHeight / 2f, baseAlpha = baseAlpha, lit = false,
                    )
                }
            }
        }

        when (val item = snap.items.getOrNull(slot)) {
            null -> Unit
            is NoteItem -> {
                val alphaValue = if (activeSlot >= 0) {
                    Pulse.alpha(snap.positionMs - item.startMs, snap.settings.reduceMotion)
                } else {
                    0.45f
                }
                drawNote(canvas, paint, activeSize * 1.1f, centerX, centerY, alphaValue)
            }
            is LyricItem -> {
                val layout = cache.lineLayout(slot, item.line, activeSize)
                val top = centerY - layout.blockHeight / 2f
                drawLine(
                    canvas, paint, cache, snap, slot, item.line, activeSize, centerX, top,
                    baseAlpha = 0.50f, lit = activeSlot >= 0,
                )
            }
        }
    }

    private fun drawLine(
        canvas: Canvas,
        paint: Paint,
        cache: TextLayoutCache,
        snap: Snapshot,
        itemIndex: Int,
        line: LyricLine,
        textSizePx: Float,
        centerX: Float,
        topY: Float,
        baseAlpha: Float,
        lit: Boolean,
    ) {
        val layout = cache.lineLayout(itemIndex, line, textSizePx)
        paint.textSize = textSizePx
        if (layout.rows.isEmpty()) return
        val multiWord = line.words.size > 1
        val plain = snap.sync == SyncLevel.PLAIN
        for ((rowIndex, row) in layout.rows.withIndex()) {
            val rowLeft = centerX - row.width / 2f
            val baseline = topY + rowIndex * layout.lineHeight + textSizePx * 0.98f
            for (placed in row.words) {
                val word = line.words.getOrNull(placed.wordIndex) ?: continue
                val x = rowLeft + placed.x
                if (plain) {
                    val a = if (lit) 0.88f else baseAlpha
                    paint.color = Color.argb((a * 255f).roundToInt().coerceIn(0, 255), 255, 255, 255)
                    canvas.drawText(placed.text, x, baseline, paint)
                    continue
                }
                val progress = if (lit) wordProgress(snap, line, word, multiWord) else 0f
                paint.color = Color.argb((baseAlpha * 255f).roundToInt().coerceIn(0, 255), 255, 255, 255)
                canvas.drawText(placed.text, x, baseline, paint)
                if (lit && progress > 0f) {
                    canvas.save()
                    canvas.clipRect(
                        x - 2f,
                        baseline - textSizePx * 1.08f,
                        x + placed.width * progress + 1f,
                        baseline + textSizePx * 0.32f,
                    )
                    paint.color = Color.WHITE
                    canvas.drawText(placed.text, x, baseline, paint)
                    canvas.restore()
                }
            }
        }
    }

    private fun wordProgress(snap: Snapshot, line: LyricLine, word: LyricWord, multiWord: Boolean): Float {
        val pos = snap.positionMs
        if (pos < word.startMs) return 0f
        if (snap.settings.reduceMotion) return 1f
        val perWord = multiWord && snap.sync == SyncLevel.WORD
        val span = if (perWord) {
            (word.endMs - word.startMs).coerceAtLeast(1L).toFloat()
        } else {
            LINE_SWEEP_MS
        }
        return ((pos - word.startMs).toFloat() / span).coerceIn(0f, 1f)
    }

    private fun drawNote(
        canvas: Canvas,
        paint: Paint,
        textSizePx: Float,
        centerX: Float,
        centerY: Float,
        alpha: Float,
    ) {
        paint.textSize = textSizePx
        paint.color = Color.argb((alpha.coerceIn(0f, 1f) * 255f).roundToInt(), 255, 255, 255)
        val glyph = "♪"
        val width = paint.measureText(glyph)
        val metrics = paint.fontMetrics
        val baseline = centerY - (metrics.ascent + metrics.descent) / 2f
        canvas.drawText(glyph, centerX - width / 2f, baseline, paint)
    }

    private fun drawCredit(canvas: Canvas, paint: Paint, credit: String, w: Float, h: Float, fs: Float) {
        paint.textSize = fs * 0.30f
        paint.color = Color.argb(150, 255, 255, 255)
        val width = paint.measureText(credit)
        canvas.drawText(credit, (w - width) / 2f, h - fs * 0.16f, paint)
    }

    private fun spToPx(sp: Float): Float =
        TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_SP, sp, resources.displayMetrics)

    private fun dp(value: Float): Float = value * density

    companion object {
        private const val LINE_SWEEP_MS = 320f
    }
}
