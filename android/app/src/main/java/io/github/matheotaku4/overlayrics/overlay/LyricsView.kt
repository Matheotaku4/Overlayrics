package io.github.matheotaku4.overlayrics.overlay

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BlurMaskFilter
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.LinearGradient
import android.graphics.Matrix
import android.graphics.Paint
import android.graphics.RadialGradient
import android.graphics.Rect
import android.graphics.RectF
import android.graphics.Shader
import android.graphics.Typeface
import android.os.SystemClock
import android.util.TypedValue
import android.view.Choreographer
import android.view.MotionEvent
import android.view.View
import io.github.matheotaku4.overlayrics.data.OverlaySettings
import io.github.matheotaku4.overlayrics.data.OverlayStyle
import io.github.matheotaku4.overlayrics.lyrics.LyricLine
import io.github.matheotaku4.overlayrics.lyrics.LyricPart
import io.github.matheotaku4.overlayrics.lyrics.LyricWord
import io.github.matheotaku4.overlayrics.lyrics.LyricsDoc
import io.github.matheotaku4.overlayrics.lyrics.SyncLevel
import kotlin.math.abs
import kotlin.math.ceil
import kotlin.math.floor
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt

/**
 * Vue de l'overlay : rendu Canvas du thème « Better Lyrics » du bureau, en
 * pixels logiques (largeur 920 Karaoké / 760 Défilement / 660 Panneau, texte
 * 44 px, marges 36 / 72, rayon 22, contour 1,5) mis à l'échelle de la largeur
 * réelle de la fenêtre.
 *
 * Animations (voir [BetterLyricsMotion], porté de `site/app.js`) :
 * balayage doux par mot et par syllabe, halo, oscillation du mot actif, vague
 * de lettres en cascade, fondu d'apparition (330 ms), focus des lignes
 * voisines (opacités, flou, échelle 166 ms), défilement chronométré
 * (~825 ms, ease 0.86/0/0.2/1) ciblé à 37 % (40 % en Panneau) avec 0,5 s
 * d'avance, points instrumentaux à 1100 ms, et scène Karaoké (380 ms,
 * fondu 300 ms + 70 ms, sortie 220 ms, ligne suivante à 0,6 em).
 */
class LyricsView(context: Context) : View(context) {

    data class Snapshot(
        val doc: LyricsDoc?,
        val docVersion: Int,
        val positionMs: Long,
        val playing: Boolean,
        val settings: OverlaySettings,
        val state: LyricsUiState = LyricsUiState.Idle,
        val title: String? = null,
        val artist: String? = null,
        val cover: Bitmap? = null,
        val hidden: Boolean = false,
    )

    /** Callbacks du mode édition (déplacements en pixels logiques). */
    interface EditCallbacks {
        fun onMoveBy(dxLogical: Float, dyLogical: Float)
        fun onResizeBy(dwLogical: Float, dhLogical: Float)
        fun onFontScale(factor: Float)
    }

    var source: (() -> Snapshot?)? = null
        set(value) {
            field = value
            refresh()
        }

    var editCallbacks: EditCallbacks? = null

    private val density = resources.displayMetrics.density
    private val choreographer = Choreographer.getInstance()

    private val fillPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        typeface = Typeface.create("sans-serif", Typeface.BOLD)
    }
    private val outlinePaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        typeface = Typeface.create("sans-serif", Typeface.BOLD)
    }
    private val glowPaint = Paint(Paint.ANTI_ALIAS_FLAG)
    private val bgPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.FILL }
    private val ringPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.STROKE }
    private val coverPaint = Paint(Paint.ANTI_ALIAS_FLAG or Paint.FILTER_BITMAP_FLAG)
    private val overlayPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.FILL }
    private val coverRect = RectF()
    private val srcRect = Rect()
    private val dstRect = RectF()

    private var attached = false
    private var looping = false
    private var shown = false
    private var needsFrame = false
    private var lastFrameMs = 0L
    private var lastSnapshot: Snapshot? = null

    // ---- géométrie logique de l'image courante
    private var scale = 1f
    private var logicalW = 920f
    private var logicalH = 200f

    // ---- contenu et mise en page
    private var doc: LyricsDoc? = null
    private var items: List<DisplayItem> = emptyList()
    private var lastDocVersion = -1
    private var lastDocRef: LyricsDoc? = null
    private var lastShowInstrumental: Boolean? = null
    private var lastGapMs: Int = -1
    private var itemTops = FloatArray(0)
    private var itemHeights = FloatArray(0)
    private var totalHeight = 0f

    private data class LayoutKey(
        val docVersion: Int,
        val styleId: String,
        val fontPx: Float,
        val lineHeight: Float,
        val showInstrumental: Boolean,
        val gapMs: Int,
        val w: Int,
        val h: Int,
        val showCover: Boolean,
        val showTrackInfo: Boolean,
        val showCredit: Boolean,
        val marginX: Int,
        val fontFamily: String,
    )

    private var layoutSig: LayoutKey? = null
    private val blockCache = HashMap<Long, BlBlock>()
    private var textLeft = 0f
    private var textWidth = 0f
    private var viewTop = 0f
    private var viewBottom = 0f
    private var targetRatio = BetterLyricsMotion.SCROLL_TARGET_RATIO
    private var panelCover = false
    private var coverLeft = 0f
    private var coverTop = 0f
    private var coverSize = 0f
    private var headerTitleY = 0f
    private var headerArtistY = 0f
    private var headerX = 0f

    // ---- état d'animation
    private var activeIdx = -1
    private var focus = HashMap<Int, FocusTransition>()
    private var focusInit = false
    private var focusIdx: Int? = null
    private var lastActiveRow = -2
    private var curves: Array<ScrollCurves> = emptyArray()
    private var committedTop = 0f
    private var committedLead = -1
    private var hlValid = false
    private var hlActive = -1
    private var hlPrev = -1
    private var hlLeftAt = 0L
    private var lastTMs = 0L
    private var hasFrame = false
    private var stageIdx = -1
    private var stagePrev = -1
    private var stageStartMs = -1L
    private var waveKey = Long.MIN_VALUE
    private var waveWindows: List<BetterLyricsMotion.WaveWindow> = emptyList()
    private var editMode = false

    // ---- gestes du mode édition
    private var touchMode = 0 // 0 aucun, 1 déplacement, 2 redimensionnement
    private var lastTouchX = 0f
    private var lastTouchY = 0f
    private var lastSpan = 0f

    private val frameCallback = Choreographer.FrameCallback {
        looping = false
        if (!attached) return@FrameCallback
        val now = SystemClock.elapsedRealtime()
        val limit = lastSnapshot?.settings?.fpsLimit?.coerceIn(OverlaySettings.MIN_FPS, OverlaySettings.MAX_FPS) ?: 60
        val interval = 1000f / limit
        if (now - lastFrameMs >= interval) {
            lastFrameMs = now
            step(now)
            invalidate()
        }
        if (needsFrame) scheduleFrame()
    }

    /** Redemande une image après un changement d'état (lecteur, paroles, réglages). */
    fun refresh() {
        if (!attached) return
        step(SystemClock.elapsedRealtime())
        invalidate()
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
        if (w != oldw || h != oldh) refresh()
    }

    private fun scheduleFrame() {
        if (!attached || looping) return
        looping = true
        choreographer.postFrameCallback(frameCallback)
    }

    override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
        val width = MeasureSpec.getSize(widthMeasureSpec)
        val height = if (MeasureSpec.getMode(heightMeasureSpec) == MeasureSpec.EXACTLY) {
            MeasureSpec.getSize(heightMeasureSpec)
        } else {
            val s = lastSnapshot
            if (s != null) OverlayMetrics.heightPx(s.settings, width.coerceAtLeast(1), density)
            else dp(120f).roundToInt()
        }
        setMeasuredDimension(width, height)
    }

    // ------------------------------------------------------------------ step

    private fun resetScrollState() {
        activeIdx = -1
        focus = HashMap()
        focusInit = false
        focusIdx = null
        lastActiveRow = -2
        curves = Array(items.size) { ScrollCurves() }
        committedTop = 0f
        committedLead = -1
        hlValid = false
        hlActive = -1
        hlPrev = -1
        hlLeftAt = 0L
        lastTMs = 0L
        hasFrame = false
        stageIdx = -1
        stagePrev = -1
        stageStartMs = -1L
        waveKey = Long.MIN_VALUE
    }

    private fun step(now: Long) {
        val snap = source?.invoke()
        lastSnapshot = snap
        if (snap == null || snap.hidden || width <= 0 || height <= 0) {
            shown = false
            needsFrame = false
            editMode = snap?.settings?.editMode == true
            return
        }
        shown = true
        val settings = snap.settings
        editMode = settings.editMode
        val style = settings.style
        val wPx = width.toFloat()
        scale = (wPx / style.defaultWidth()).coerceAtLeast(0.01f)
        logicalW = style.defaultWidth()
        logicalH = height / scale
        updateTypeface(settings.fontFamily)

        val newDoc = snap.doc
        val docChanged = snap.docVersion != lastDocVersion || newDoc !== lastDocRef
        val itemsCfgChanged = !docChanged && doc != null &&
            (settings.showInstrumental != lastShowInstrumental || settings.instrumentalGapMs != lastGapMs)
        if (docChanged || itemsCfgChanged) {
            lastDocVersion = snap.docVersion
            lastDocRef = newDoc
            lastShowInstrumental = settings.showInstrumental
            lastGapMs = settings.instrumentalGapMs
            doc = newDoc
            items = if (newDoc == null) {
                emptyList()
            } else {
                DisplayList.build(
                    doc = newDoc,
                    showInstrumental = settings.showInstrumental,
                    durationMs = newDoc.durationMs,
                    minGapMs = settings.instrumentalGapMs.toLong(),
                )
            }
            layoutSig = null
            resetScrollState()
        }
        recomputeLayout(settings, style, snap)
        if (doc == null) {
            needsFrame = snap.playing && snap.state is LyricsUiState.Instrumental
            activeIdx = -1
            alpha = settings.opacity.coerceIn(0f, 1f)
            return
        }
        val pos = snap.positionMs
        val found = DisplayList.indexAt(items, pos)
        val rm = settings.reduceMotion
        alpha = settings.opacity.coerceIn(0f, 1f)

        if (style == OverlayStyle.KARAOKE) {
            val idx = found.coerceAtLeast(0)
            activeIdx = idx
            if (idx != stageIdx) {
                val prev = stageIdx
                stagePrev = if (prev != -1 && idx != prev) prev else -1
                stageIdx = idx
                stageStartMs = now
            }
            val stageRunning = stageStartMs >= 0 && now - stageStartMs < 420L
            needsFrame = snap.playing || stageRunning
            if (needsFrame) scheduleFrame()
            return
        }

        // Défilement / Panneau : moteur de la référence site/app.js.
        // Horloge de défilement = position + 500 ms ; focus sur focused[0] ;
        // commit quand l'horloge atteint le début de la ligne de tête ;
        // courbes additives par ligne (planLineScroll + ScrollCurves).
        val idx = found.coerceAtLeast(0)
        activeIdx = idx
        if (curves.size != items.size) curves = Array(items.size) { ScrollCurves() }
        val timings = lineTimings()
        val scrollTime = pos + BetterLyricsMotion.SCROLL_TIMING_OFFSET_MS
        val focused = BetterLyricsMotion.focusedLines(timings, scrollTime, BetterLyricsMotion.EARLY_SCROLL_CONSIDER_MS)
        val newFocusIdx: Int? = focused.firstOrNull()
        val activeRow = found
        val jumped = hasFrame && (pos + 1 < lastTMs || pos > lastTMs + 500)
        val snapAnim = !hasFrame || jumped || rm
        lastTMs = pos
        hasFrame = true
        val activeChanged = lastActiveRow != activeRow
        val focusChanged = focusIdx != newFocusIdx
        if (snapAnim || activeChanged || focusChanged || !focusInit) {
            updateFocus(newFocusIdx, activeRow, settings, now, snapAnim)
        }
        // Fondu de sortie (500 ms) du surlignage de la ligne qui cesse d'être chantée.
        val activeLyric = if (activeRow >= 0 && items.getOrNull(activeRow) is LyricItem) activeRow else -1
        if (!hlValid || snapAnim) {
            hlValid = true
            hlActive = activeLyric
            hlPrev = -1
            hlLeftAt = now
        } else if (hlActive != activeLyric) {
            hlPrev = hlActive
            hlLeftAt = now
            hlActive = activeLyric
        }
        // Commit du défilement.
        val followed = if (focused.isNotEmpty()) focused else listOf(0)
        val lead = followed.last()
        val vh = (viewBottom - viewTop).coerceAtLeast(1f)
        val commit = snapAnim || (lead in items.indices && scrollTime >= timings[lead].startMs && committedLead != lead)
        if (commit) {
            val dec = BetterLyricsMotion.computeScrollDecision(
                timings = timings,
                viewportH = vh,
                targetRatio = targetRatio,
                scrollTimeMs = scrollTime,
                earlyMs = BetterLyricsMotion.EARLY_SCROLL_CONSIDER_MS,
                endingMs = BetterLyricsMotion.LYRIC_ENDING_THRESHOLD_MS,
            )
            if (dec != null) {
                val maxScroll = max(0f, totalHeight - vh)
                val target = dec.toScrollTop.coerceIn(0f, maxScroll)
                val delta = target - committedTop
                if (snapAnim) {
                    for (c in curves) c.clear()
                    committedTop = target
                } else {
                    if (abs(delta) > BetterLyricsMotion.SCROLL_DEADBAND_PX) {
                        val plan = BetterLyricsMotion.planLineScroll(
                            lines = timings.map { BetterLyricsMotion.ScrollLine(it.top, it.height) },
                            activeIndex = dec.lead,
                            fromTop = committedTop,
                            toTop = target,
                            viewportH = vh,
                            differentialEffects = !rm,
                            continuesEngineScroll = true,
                            forceFullStagger = false,
                        )
                        for (p in plan) curves.getOrNull(p.lineIndex)?.add(now, delta, p.durationMs.toFloat(), BetterLyricsMotion.SCROLL_EASE)
                    }
                    committedTop = target
                }
                committedLead = dec.lead
            }
        }
        for (c in curves) c.prune(now)
        lastActiveRow = activeRow
        focusIdx = newFocusIdx
        focusInit = true
        val curvesActive = curves.any { it.active(now) }
        val exitRunning = hlPrev >= 0 && now - hlLeftAt < BetterLyricsMotion.HIGHLIGHT_FADE_OUT_MS
        val focusRunning = focus.values.any { t ->
            (t.opacity.durMs > 0f && now - t.opacity.startMs < t.opacity.durMs) ||
                (t.blur.durMs > 0f && now - t.blur.startMs < t.blur.durMs) ||
                (t.scale.durMs > 0f && now - t.scale.startMs < t.scale.durMs)
        }
        needsFrame = snap.playing || curvesActive || exitRunning || focusRunning
        if (needsFrame) scheduleFrame()
    }

    private fun updateTypeface(family: String) {
        val name = family.trim().ifEmpty { "sans-serif" }
        val typeface = try {
            if (name == "sans-serif" || name == "default") Typeface.create("sans-serif", Typeface.BOLD)
            else Typeface.create(name, Typeface.BOLD)
        } catch (_: Exception) {
            Typeface.create("sans-serif", Typeface.BOLD)
        }
        if (fillPaint.typeface != typeface) {
            fillPaint.typeface = typeface
            outlinePaint.typeface = typeface
        }
    }

    private fun recomputeLayout(settings: OverlaySettings, style: OverlayStyle, snap: Snapshot) {
        val fontPx = settings.fontSizePx
        val lh = settings.lineHeight
        val key = LayoutKey(
            docVersion = snap.docVersion,
            styleId = style.id,
            fontPx = fontPx,
            lineHeight = lh,
            showInstrumental = settings.showInstrumental,
            gapMs = settings.instrumentalGapMs,
            w = logicalW.roundToInt(),
            h = logicalH.roundToInt(),
            showCover = settings.showCover,
            showTrackInfo = settings.showTrackInfo,
            showCredit = settings.showCredit,
            marginX = settings.marginX,
            fontFamily = settings.fontFamily,
        )
        val changed = key != layoutSig
        if (changed) {
            layoutSig = key
            blockCache.clear()
        }
        val creditH = if (snap.doc?.creditText(settings.showCredit) != null) fontPx * 0.42f else 0f
        panelCover = false
        when (style) {
            OverlayStyle.PANEL -> {
                val pad = 28f
                val infoH = if (settings.showTrackInfo) 70f else 0f
                panelCover = settings.showCover
                if (settings.showCover) {
                    coverSize = 190f
                    coverLeft = pad
                    coverTop = ((logicalH - coverSize - infoH) / 2f).coerceAtLeast(pad)
                    headerX = coverLeft
                    headerTitleY = coverTop + coverSize + 30f
                    headerArtistY = headerTitleY + 26f
                    textLeft = pad + coverSize + 26f
                    textWidth = (logicalW - textLeft - pad).coerceAtLeast(80f)
                    viewTop = pad + infoH
                } else {
                    textLeft = pad
                    textWidth = (logicalW - 2 * pad).coerceAtLeast(80f)
                    headerX = pad
                    headerTitleY = pad + 24f
                    headerArtistY = headerTitleY + 26f
                    viewTop = pad + infoH
                }
                viewBottom = logicalH - pad - creditH
                targetRatio = BetterLyricsMotion.PANEL_TARGET_RATIO
            }
            OverlayStyle.SCROLL -> {
                textLeft = settings.marginX.toFloat()
                textWidth = (logicalW - 2 * textLeft).coerceAtLeast(80f)
                viewTop = 22f
                viewBottom = logicalH - 18f - creditH
                targetRatio = BetterLyricsMotion.SCROLL_TARGET_RATIO
            }
            OverlayStyle.KARAOKE -> {
                textLeft = 40f
                textWidth = (logicalW - 2 * textLeft).coerceAtLeast(80f)
                viewTop = 14f
                viewBottom = logicalH - 14f - creditH
                targetRatio = BetterLyricsMotion.SCROLL_TARGET_RATIO
            }
        }
        if ((viewBottom - viewTop) < fontPx) viewBottom = viewTop + fontPx
        if (changed || itemTops.size != items.size) {
            itemTops = FloatArray(items.size)
            itemHeights = FloatArray(items.size)
            var y = 0f
            val gap = fontPx * 0.45f
            for (i in items.indices) {
                itemTops[i] = y
                val item = items[i]
                val h = when (item) {
                    is NoteItem -> fontPx * 1.15f
                    is LyricItem -> {
                        val main = blockFor(i, item.line, fontPx, textWidth, lh)
                        var total = main.height
                        if (item.line.background.isNotEmpty()) {
                            total += blockForBackground(i, item.line, fontPx * 0.66f, textWidth, 1.15f).height
                        }
                        total
                    }
                }
                itemHeights[i] = h
                y += h + gap
            }
            totalHeight = if (items.isEmpty()) 0f else y - gap
        }
    }

    private fun wordTexts(line: LyricLine): List<String> {
        val words = line.words.ifEmpty {
            if (line.text.isBlank()) emptyList() else listOf(LyricWord(line.text, line.startMs, line.endMs))
        }
        return words.map { w -> if (w.text.isNotBlank()) w.text else w.parts.joinToString("") { it.text } }
    }

    private fun blockFor(itemIndex: Int, line: LyricLine, fontPx: Float, maxWidth: Float, lh: Float): BlBlock {
        val key = itemIndex.toLong() * 1_000_003L + fontPx.roundToInt() * 131L
        blockCache[key]?.let { return it }
        val block = BlLayout.measure(fillPaint, fontPx, wordTexts(line), maxWidth, lh)
        blockCache[key] = block
        return block
    }

    private fun blockForBackground(itemIndex: Int, line: LyricLine, fontPx: Float, maxWidth: Float, lh: Float): BlBlock {
        val key = 500_000_000L + itemIndex.toLong() * 1_000_003L + fontPx.roundToInt() * 131L
        blockCache[key]?.let { return it }
        val texts = line.background.map { w -> "(" + w.text + ")" }
        val block = BlLayout.measure(fillPaint, fontPx, texts, maxWidth, lh)
        blockCache[key] = block
        return block
    }

    private fun lineTimings(): List<BetterLyricsMotion.LineTiming> = items.mapIndexed { i, item ->
        BetterLyricsMotion.LineTiming(
            startMs = item.startMs,
            durationMs = max(item.endMs - item.startMs, 1L),
            top = itemTops[i],
            height = itemHeights[i],
        )
    }

    private fun updateFocus(focusIdx: Int?, activeRow: Int, settings: OverlaySettings, now: Long, snap: Boolean) {
        val fontPx = settings.fontSizePx
        val panel = settings.style == OverlayStyle.PANEL
        for (i in items.indices) {
            val look = if (focusIdx == null) {
                // Aucune ligne suivie : toutes les lignes sont nettes ; seule l'active garde son échelle.
                BetterLyricsMotion.FocusLook(
                    opacity = 1f,
                    blurPx = 0f,
                    scale = if (activeRow == i) 1f else BetterLyricsMotion.REST_SCALE,
                )
            } else {
                val base = BetterLyricsMotion.focusLook((i - focusIdx).toFloat(), fontPx)
                BetterLyricsMotion.FocusLook(
                    opacity = if (panel) max(base.opacity, 0.42f) else base.opacity,
                    blurPx = if (panel) 0f else base.blurPx,
                    scale = if (activeRow == i) 1f else BetterLyricsMotion.REST_SCALE,
                )
            }
            val target = if (items[i] is NoteItem) look.copy(scale = 1f) else look
            val t = focus.getOrPut(i) { FocusTransition().also { ft -> ft.snap(target) } }
            if (snap) t.snap(target) else t.retarget(target, now)
        }
        focusInit = true
    }

    private fun focusLookAt(i: Int, now: Long): BetterLyricsMotion.FocusLook {
        val t = focus[i] ?: return BetterLyricsMotion.FocusLook(1f, 0f, 1f)
        return t.look(now)
    }

    // ------------------------------------------------------------------ draw

    override fun onDraw(canvas: Canvas) {
        val snap = lastSnapshot
        if (!shown || snap == null) return
        val settings = snap.settings
        val style = settings.style
        val now = SystemClock.elapsedRealtime()
        val rm = settings.reduceMotion

        canvas.save()
        canvas.scale(scale, scale)

        // Fond
        if (settings.background && settings.backgroundOpacity > 0.001f) {
            val a = (settings.backgroundOpacity.coerceIn(0f, 1f) * 255f).roundToInt()
            bgPaint.color = Color.argb(a, 0, 0, 0)
            canvas.drawRoundRect(0f, 0f, logicalW, logicalH, settings.radius, settings.radius, bgPaint)
        }

        val currentDoc = doc
        if (currentDoc == null) {
            drawStatus(canvas, snap, settings)
        } else if (style == OverlayStyle.KARAOKE) {
            drawKaraoke(canvas, snap, currentDoc, settings, now, rm)
        } else {
            drawScrolling(canvas, snap, currentDoc, settings, style, now, rm)
        }

        if (style == OverlayStyle.PANEL && currentDoc != null) {
            drawPanelExtras(canvas, snap, currentDoc, settings)
        }

        // Crédit (toujours affiché pour Unison / YouLyPlus / lrc.red)
        val credit = currentDoc?.creditText(settings.showCredit)
        if (credit != null) {
            fillPaint.textSize = max(settings.fontSizePx * 0.28f, 10f)
            fillPaint.color = Color.argb(150, 255, 255, 255)
            fillPaint.maskFilter = null
            fillPaint.shader = null
            val w = fillPaint.measureText(credit)
            canvas.drawText(credit, (logicalW - w) / 2f, logicalH - 12f, fillPaint)
        }

        if (settings.editMode) drawEditChrome(canvas, settings)
        canvas.restore()
    }

    private fun drawStatus(canvas: Canvas, snap: Snapshot, settings: OverlaySettings) {
        val fontPx = settings.fontSizePx
        val centerX = logicalW / 2f
        val centerY = logicalH / 2f
        val state = snap.state
        if (doc?.instrumentalOnly == true || state is LyricsUiState.Instrumental) {
            if (settings.showInstrumental) {
                drawDots(canvas, centerX, centerY, fontPx * 1.5f, snap.positionMs, 1f, settings.reduceMotion)
            }
            return
        }
        val paused = state is LyricsUiState.Idle && snap.title != null && !snap.playing
        val title: String
        val subtitle: String?
        when (state) {
            LyricsUiState.Loading -> {
                title = "Recherche des paroles…"
                subtitle = null
            }
            LyricsUiState.NotFound -> {
                title = "Aucune parole trouvée"
                subtitle = snap.title?.takeIf { it.isNotBlank() }
            }
            is LyricsUiState.Error -> {
                title = "Paroles indisponibles pour le moment"
                subtitle = state.message
            }
            else -> if (paused) {
                title = "Lecture en pause"
                subtitle = listOf(snap.title.orEmpty(), snap.artist.orEmpty())
                    .filter { it.isNotBlank() }
                    .joinToString(" — ")
                    .ifBlank { null }
            } else {
                title = "En attente de musique…"
                subtitle = "Lancez une lecture pour afficher les paroles"
            }
        }
        fillPaint.maskFilter = null
        fillPaint.shader = null
        fillPaint.textSize = max(fontPx * 0.52f, 12f)
        fillPaint.color = Color.argb(225, 255, 255, 255)
        val tw = fillPaint.measureText(title)
        val titleBaseline = centerY + if (subtitle != null) -fontPx * 0.12f else fontPx * 0.18f
        canvas.drawText(title, centerX - tw / 2f, titleBaseline, fillPaint)
        if (subtitle != null) {
            fillPaint.textSize = max(fontPx * 0.30f, 10f)
            fillPaint.color = Color.argb(140, 255, 255, 255)
            val sw = fillPaint.measureText(subtitle)
            canvas.drawText(subtitle, centerX - sw / 2f, titleBaseline + fontPx * 0.55f, fillPaint)
        }
    }

    private fun drawDots(canvas: Canvas, centerX: Float, centerY: Float, fontPx: Float, elapsedMs: Long, alpha: Float, rm: Boolean) {
        val radius = 0.15f * fontPx
        val gap = 0.78f * fontPx
        for (i in -1..1) {
            val k = BetterLyricsMotion.instrumentalDot(elapsedMs, i + 1)
            val r = if (rm) radius else radius * k
            val a = (alpha * (if (rm) 0.85f else 0.92f) * 255f).roundToInt().coerceIn(0, 255)
            bgPaint.color = Color.argb(a, 255, 255, 255)
            canvas.drawCircle(centerX + i * gap, centerY, r, bgPaint)
        }
    }

    // -------------------------------------------------------------- Karaoké

    private fun drawKaraoke(
        canvas: Canvas,
        snap: Snapshot,
        doc: LyricsDoc,
        settings: OverlaySettings,
        now: Long,
        rm: Boolean,
    ) {
        if (items.isEmpty()) {
            drawStatus(canvas, snap, settings)
            return
        }
        val idx = activeIdx.coerceIn(0, items.lastIndex)
        val item = items[idx]
        val fontPx = settings.fontSizePx
        val centerX = logicalW / 2f
        val viewCenter = (viewTop + viewBottom) / 2f
        val pos = snap.positionMs
        val stageElapsed = if (stageIdx == idx && stageStartMs >= 0) now - stageStartMs else Long.MAX_VALUE
        val stageT = if (rm || stageElapsed == Long.MAX_VALUE) 1f else KARAOKE_EASE((stageElapsed / 380f).coerceIn(0f, 1f))

        // Ancienne ligne qui s'efface (220 ms) et monte avec la scène
        val prevIdx = if (stagePrev >= 0 && stageElapsed < 380L) stagePrev else -1
        if (prevIdx in items.indices) {
            val prevItem = items[prevIdx]
            if (prevItem is LyricItem && prevIdx != idx) {
                val prevBlock = blockFor(prevIdx, prevItem.line, fontPx, textWidth, settings.lineHeight)
                val out = if (rm) 0f else (1f - (stageElapsed / 220f).coerceIn(0f, 1f))
                val prevTop = viewCenter - prevBlock.height / 2f - stageT * (fontPx * 0.32f + prevBlock.height * 0.35f)
                canvas.save()
                canvas.translate(0f, -stageT * fontPx * 0.32f)
                drawLineBlock(
                    canvas, prevBlock, prevItem.line, idx = prevIdx, settings = settings, left = textLeft,
                    width = textWidth, top = prevTop, align = Align.CENTER, lineAlpha = out * 0.9f,
                    state = LineState.SUNG, pos = pos, now = now, rm = true, focusBlur = 0f, focusScale = 1f,
                )
                canvas.restore()
            }
        }

        if (item is NoteItem) {
            drawDots(canvas, centerX, viewCenter, fontPx * 1.35f, pos - item.startMs, 1f, rm)
            return
        }
        item as LyricItem
        val activeBlock = blockFor(idx, item.line, fontPx, textWidth, settings.lineHeight)
        val nextItem = items.getOrNull(idx + 1) as? LyricItem
        val nextFont = fontPx * 0.62f
        val nextBlock = nextItem?.let { blockFor(idx + 1, it.line, nextFont, textWidth, settings.lineHeight) }
        val gap = fontPx * 0.6f
        val total = activeBlock.height + if (nextBlock != null) gap + nextBlock.height else 0f
        val baseTop = viewTop + ((viewBottom - viewTop) - total) / 2f
        val nextTop = baseTop + activeBlock.height + gap

        // Ligne entrante : monte de la place de la ligne suivante (0,32 em de marge)
        val enterTop = if (rm) baseTop else baseTop + (1f - stageT) * (nextTop - baseTop + 0.32f * fontPx)
        val enterAlpha = if (rm) 1f else BetterLyricsMotion.EASE(((stageElapsed - 70f) / 300f).coerceIn(0f, 1f))
        val isActive = pos >= item.line.startMs
        val state = if (isActive) {
            if (doc.sync == SyncLevel.WORD || doc.sync == SyncLevel.SYLLABLE) LineState.ACTIVE_WORDS else LineState.ACTIVE_LINE
        } else {
            LineState.FUTURE
        }
        drawLineBlock(
            canvas, activeBlock, item.line, idx = idx, settings = settings, left = textLeft,
            width = textWidth, top = enterTop, align = Align.CENTER, lineAlpha = enterAlpha,
            state = state, pos = pos, now = now, rm = rm, focusBlur = 0f, focusScale = 1f,
        )
        if (nextBlock != null && nextItem != null) {
            drawLineBlock(
                canvas, nextBlock, nextItem.line, idx = idx + 1, settings = settings, left = textLeft,
                width = textWidth, top = nextTop, align = Align.CENTER, lineAlpha = 0.36f,
                state = LineState.FUTURE, pos = pos, now = now, rm = rm, focusBlur = 0f, focusScale = 1f,
            )
        }
    }

    // ------------------------------------------------------- Défilement/Panneau

    private fun drawScrolling(
        canvas: Canvas,
        snap: Snapshot,
        doc: LyricsDoc,
        settings: OverlaySettings,
        style: OverlayStyle,
        now: Long,
        rm: Boolean,
    ) {
        if (items.isEmpty()) {
            drawStatus(canvas, snap, settings)
            return
        }
        val pos = snap.positionMs
        val fontPx = settings.fontSizePx
        val activeRow = lastActiveRow
        for (i in items.indices) {
            val curve = curves.getOrNull(i)?.offset(now) ?: 0f
            val top = viewTop + itemTops[i] - committedTop + curve
            val h = itemHeights[i]
            if (top + h < viewTop - fontPx || top > viewBottom + fontPx) continue
            val look = focusLookAt(i, now)
            when (val item = items[i]) {
                is NoteItem -> {
                    val active = i == activeRow
                    val elapsed = pos - item.startMs
                    val x = textLeft + textWidth / 2f
                    drawDots(canvas, x, top + h / 2f, fontPx, elapsed, look.opacity * (if (active) 1f else 0.8f), rm)
                }
                is LyricItem -> {
                    val block = blockFor(i, item.line, fontPx, textWidth, settings.lineHeight)
                    val exiting = i == hlPrev && i != activeRow
                    val exitFade = if (exiting && now >= hlLeftAt) BetterLyricsMotion.fadeOut(now - hlLeftAt) else 0f
                    val state = when {
                        i == activeRow && pos >= item.line.startMs -> if (doc.sync == SyncLevel.WORD || doc.sync == SyncLevel.SYLLABLE) LineState.ACTIVE_WORDS else LineState.ACTIVE_LINE
                        i == activeRow -> LineState.FUTURE
                        i < activeRow -> if (exiting && exitFade > 0.001f) LineState.EXIT else LineState.SUNG
                        else -> LineState.FUTURE
                    }
                    val align = if (doc.isSecondarySinger(item.line)) Align.RIGHT else Align.CENTER
                    drawLineBlock(
                        canvas, block, item.line, idx = i, settings = settings, left = textLeft,
                        width = textWidth, top = top, align = align, lineAlpha = look.opacity,
                        state = state, pos = pos, now = now, rm = rm,
                        focusBlur = look.blurPx, focusScale = look.scale, exitFade = exitFade,
                    )
                    if (item.line.background.isNotEmpty()) {
                        val bgBlock = blockForBackground(i, item.line, fontPx * 0.66f, textWidth, 1.15f)
                        val bgTop = top + block.height
                        val bgFactor = if (i < activeRow) 0.55f else 0.30f
                        drawPlainBlock(
                            canvas, bgBlock, item.line.background, left = textLeft, width = textWidth,
                            top = bgTop, align = align, alpha = look.opacity * bgFactor,
                        )
                    }
                }
            }
        }
    }

    private fun drawPlainBlock(
        canvas: Canvas,
        block: BlBlock,
        words: List<LyricWord>,
        left: Float,
        width: Float,
        top: Float,
        align: Align,
        alpha: Float,
    ) {
        fillPaint.maskFilter = null
        fillPaint.shader = null
        fillPaint.textSize = block.fontPx
        fillPaint.color = Color.argb((alpha.coerceIn(0f, 1f) * 255f).roundToInt(), 255, 255, 255)
        for ((r, row) in block.rows.withIndex()) {
            val rowLeft = when (align) {
                Align.LEFT -> left
                Align.CENTER -> left + (width - row.width) / 2f
                Align.RIGHT -> left + width - row.width
            }
            val baseline = top + block.baseline(r, fillPaint)
            var prevEnd = 0f
            for (pw in row.words) {
                // Les mots de fond sont dessinés avec un espace entre chaque.
                val space = if (pw === row.words.first()) 0f else fillPaint.measureText(" ") * 0.5f
                val x = rowLeft + pw.x + space
                canvas.drawText(pw.text, x, baseline, fillPaint)
                prevEnd = x + pw.width
            }
            @Suppress("UNUSED_VARIABLE")
            val unused = prevEnd
        }
    }

    // --------------------------------------------------------------- Panneau

    private fun drawPanelExtras(canvas: Canvas, snap: Snapshot, doc: LyricsDoc, settings: OverlaySettings) {
        val fontPx = settings.fontSizePx
        if (settings.showCover) {
            val bmp = snap.cover
            coverRect.set(coverLeft, coverTop, coverLeft + coverSize, coverTop + coverSize)
            val radius = settings.radius.coerceAtMost(28f)
            canvas.save()
            val clip = android.graphics.Path()
            clip.addRoundRect(coverRect, radius, radius, android.graphics.Path.Direction.CW)
            canvas.clipPath(clip)
            if (bmp != null) {
                val size = min(bmp.width, bmp.height)
                srcRect.set((bmp.width - size) / 2, (bmp.height - size) / 2, (bmp.width + size) / 2, (bmp.height + size) / 2)
                dstRect.set(coverRect)
                canvas.drawBitmap(bmp, srcRect, dstRect, coverPaint)
            } else {
                overlayPaint.color = Color.argb(255, 27, 27, 43)
                canvas.drawRect(coverRect, overlayPaint)
                fillPaint.textSize = coverSize * 0.42f
                fillPaint.color = Color.argb(120, 255, 255, 255)
                fillPaint.maskFilter = null
                fillPaint.shader = null
                val note = "♪"
                val nw = fillPaint.measureText(note)
                val fm = fillPaint.fontMetrics
                canvas.drawText(
                    note,
                    coverRect.centerX() - nw / 2f,
                    coverRect.centerY() - (fm.ascent + fm.descent) / 2f,
                    fillPaint,
                )
            }
            canvas.restore()
        }
        if (settings.showTrackInfo) {
            val title = snap.title?.takeIf { it.isNotBlank() } ?: doc.title.orEmpty()
            val artist = snap.artist?.takeIf { it.isNotBlank() } ?: doc.artist.orEmpty()
            val clipLeft = if (settings.showCover) headerX else textLeft
            val clipWidth = if (settings.showCover) coverSize else textWidth
            fillPaint.maskFilter = null
            fillPaint.shader = null
            if (title.isNotBlank()) {
                fillPaint.textSize = max(fontPx * 0.46f, 11f)
                fillPaint.color = Color.argb(245, 255, 255, 255)
                canvas.drawText(ellipsize(title, fillPaint, clipWidth), clipLeft, headerTitleY, fillPaint)
            }
            if (artist.isNotBlank()) {
                fillPaint.textSize = max(fontPx * 0.34f, 10f)
                fillPaint.color = Color.argb(165, 255, 255, 255)
                canvas.drawText(ellipsize(artist, fillPaint, clipWidth), clipLeft, headerArtistY, fillPaint)
            }
        }
    }

    private fun ellipsize(text: String, paint: Paint, maxWidth: Float): String {
        if (paint.measureText(text) <= maxWidth) return text
        var end = text.length
        while (end > 1 && paint.measureText(text.substring(0, end) + "…") > maxWidth) end--
        return text.substring(0, end) + "…"
    }

    // ------------------------------------------------------------ lignes

    private enum class Align { LEFT, CENTER, RIGHT }

    private enum class LineState { FUTURE, SUNG, EXIT, ACTIVE_LINE, ACTIVE_WORDS }

    private fun drawLineBlock(
        canvas: Canvas,
        block: BlBlock,
        line: LyricLine,
        idx: Int,
        settings: OverlaySettings,
        left: Float,
        width: Float,
        top: Float,
        align: Align,
        lineAlpha: Float,
        state: LineState,
        pos: Long,
        now: Long,
        rm: Boolean,
        focusBlur: Float,
        focusScale: Float,
        exitFade: Float = 0f,
    ) {
        if (block.rows.isEmpty() || lineAlpha <= 0.001f) return
        val fontPx = block.fontPx
        val words = line.words.ifEmpty {
            if (line.text.isBlank()) emptyList() else listOf(LyricWord(line.text, line.startMs, line.endMs))
        }
        val outline = settings.outline && settings.outlineWidth > 0f
        val outlineW = settings.outlineWidth
        fillPaint.textSize = fontPx
        outlinePaint.textSize = fontPx
        fillPaint.maskFilter = if (focusBlur > 0.15f) {
            try {
                BlurMaskFilter(min(focusBlur * scale.coerceAtLeast(0.5f), 12f), BlurMaskFilter.Blur.NORMAL)
            } catch (_: Exception) {
                null
            }
        } else {
            null
        }
        fillPaint.shader = null

        val anchorY = top + block.height / 2f
        canvas.save()
        if (abs(focusScale - 1f) > 0.001f) {
            canvas.scale(focusScale, focusScale, left + width / 2f, anchorY)
        }
        for ((r, row) in block.rows.withIndex()) {
            val rowLeft = when (align) {
                Align.LEFT -> left
                Align.CENTER -> left + (width - row.width) / 2f
                Align.RIGHT -> left + width - row.width
            }
            val baseline = top + block.baseline(r, fillPaint)
            for (placed in row.words) {
                val word = words.getOrNull(placed.wordIndex) ?: continue
                val text = placed.text.ifBlank { word.text }
                val x = rowLeft + placed.x
                val w = placed.width.coerceAtLeast(1f)
                val wordState = when (state) {
                    LineState.SUNG -> WordState.FULL
                    LineState.EXIT -> WordState.EXIT
                    LineState.FUTURE -> WordState.BASE
                    LineState.ACTIVE_LINE -> if (pos >= line.startMs) WordState.LINE_FADE else WordState.BASE
                    LineState.ACTIVE_WORDS -> when {
                        pos >= word.endMs && word.endMs > word.startMs -> WordState.FULL
                        pos >= word.startMs -> WordState.SWEEP
                        else -> WordState.BASE
                    }
                }
                drawWord(
                    canvas = canvas,
                    word = word,
                    displayText = text,
                    x = x,
                    width = w,
                    baseline = baseline,
                    fontPx = fontPx,
                    lineAlpha = lineAlpha,
                    state = wordState,
                    lineStartMs = line.startMs,
                    pos = pos,
                    rm = rm,
                    outline = outline,
                    outlineW = outlineW,
                    allowEffects = state == LineState.ACTIVE_WORDS && pos >= word.startMs,
                    exitFade = exitFade,
                )
            }
        }
        canvas.restore()
        fillPaint.maskFilter = null
    }

    private enum class WordState { BASE, SWEEP, LINE_FADE, FULL, EXIT }

    private fun drawWord(
        canvas: Canvas,
        word: LyricWord,
        displayText: String,
        x: Float,
        width: Float,
        baseline: Float,
        fontPx: Float,
        lineAlpha: Float,
        state: WordState,
        lineStartMs: Long,
        pos: Long,
        rm: Boolean,
        outline: Boolean,
        outlineW: Float,
        allowEffects: Boolean,
        exitFade: Float = 0f,
    ) {
        val dur = max(word.endMs - word.startMs, 0L)
        val activeWord = allowEffects && pos >= word.startMs && (dur == 0L || pos < word.endMs)
        val longWord = dur > BetterLyricsMotion.LONG_NOTE_MS
        val centerX = x + width / 2f

        // Halo du mot actif (rayon 0,8 rem → 0, alpha 50 %)
        if (activeWord && !rm) {
            val glowEm = BetterLyricsMotion.glowRadiusEm(pos, word.startMs, word.endMs)
            if (glowEm > 0.02f) {
                val r = max(glowEm * fontPx * 2.6f, 2f)
                glowPaint.shader = RadialGradient(
                    centerX, baseline - fontPx * 0.32f, r,
                    intArrayOf(
                        Color.argb((BetterLyricsMotion.GLOW_ALPHA * 0.9f * lineAlpha * 255f).roundToInt().coerceIn(0, 255), 255, 255, 255),
                        Color.argb((BetterLyricsMotion.GLOW_ALPHA * 0.35f * lineAlpha * 255f).roundToInt().coerceIn(0, 255), 255, 255, 255),
                        Color.TRANSPARENT,
                    ),
                    floatArrayOf(0f, 0.45f, 1f),
                    Shader.TileMode.CLAMP,
                )
                canvas.drawCircle(centerX, baseline - fontPx * 0.32f, r, glowPaint)
                glowPaint.shader = null
            }
        }

        // Vague de lettres (0,9 s, soulèvement 6 %, retombée 5 %, note longue × 1,08)
        if (allowEffects && !rm && dur > 0L) {
            val windows = waveFor(word, displayText.length, dur)
            if (windows.isNotEmpty()) {
                val lastEnd = windows.maxOf { it.delayMs + it.durationMs }
                if (pos >= word.startMs && pos < word.startMs + lastEnd.toLong()) {
                    drawLettersWave(
                        canvas, word, displayText, x, baseline, fontPx, lineAlpha, pos, rm,
                        outline, outlineW, windows, longWord,
                    )
                    return
                }
            }
        }

        // Oscillation du mot actif (translation 0,05 em, échelle X 1,025)
        canvas.save()
        if (activeWord && !rm) {
            val wob = BetterLyricsMotion.wobble(pos, word.startMs)
            if (wob.translateEm != 0f || wob.scaleX != 1f) {
                canvas.translate(wob.translateEm * fontPx, 0f)
                canvas.scale(wob.scaleX, 1f, centerX + wob.translateEm * fontPx, baseline)
            }
        }
        if (outline) drawOutlineText(canvas, displayText, x, baseline, lineAlpha, outlineW)
        val baseAlpha = if (state == WordState.FULL) lineAlpha else 0.3f * lineAlpha
        fillPaint.maskFilter = fillPaint.maskFilter // conservé
        fillPaint.shader = null
        fillPaint.color = Color.argb((baseAlpha.coerceIn(0f, 1f) * 255f).roundToInt(), 255, 255, 255)
        canvas.drawText(displayText, x, baseline, fillPaint)

        when (state) {
            WordState.FULL -> drawHighlight(canvas, displayText, x, baseline, lineAlpha)
            WordState.EXIT -> if (exitFade > 0f) drawHighlight(canvas, displayText, x, baseline, exitFade * lineAlpha)
            WordState.LINE_FADE -> {
                val h = if (rm) 1f else BetterLyricsMotion.fadeIn(pos, lineStartMs)
                if (h > 0f) drawHighlight(canvas, displayText, x, baseline, h * lineAlpha)
            }
            WordState.SWEEP -> drawSweep(canvas, word, displayText, x, baseline, fontPx, lineAlpha, pos, rm)
            WordState.BASE -> Unit
        }
        canvas.restore()
    }

    private fun waveFor(word: LyricWord, letters: Int, durMs: Long): List<BetterLyricsMotion.WaveWindow> {
        if (letters <= 0) return emptyList()
        if (waveKey == word.startMs && waveWindows.isNotEmpty()) return waveWindows
        val swipeDuration = durMs * BetterLyricsMotion.SWIPE_DURATION_RATIO
        val swipeLead = durMs * BetterLyricsMotion.SWIPE_LEAD_RATIO
        val windows = BetterLyricsMotion.planLetterWave(
            letterCount = letters,
            wordDurationMs = durMs,
            swipeDurationMs = swipeDuration,
            swipeLeadMs = swipeLead,
            floatDurationMs = BetterLyricsMotion.LETTER_WAVE_DURATION_MS,
        )
        waveKey = word.startMs
        waveWindows = windows
        return windows
    }

    private fun drawLettersWave(
        canvas: Canvas,
        word: LyricWord,
        text: String,
        x: Float,
        baseline: Float,
        fontPx: Float,
        lineAlpha: Float,
        pos: Long,
        rm: Boolean,
        outline: Boolean,
        outlineW: Float,
        windows: List<BetterLyricsMotion.WaveWindow>,
        longWord: Boolean,
    ) {
        val dur = max(word.endMs - word.startMs, 1L)
        val edges = BetterLyricsMotion.sweepEdges(pos, word.startMs, word.endMs)
        val total = text.length.coerceAtLeast(1)
        fillPaint.textSize = fontPx
        outlinePaint.textSize = fontPx
        fillPaint.shader = null
        // Position x de chaque caractère (mesurée sur le texte complet)
        var prevX = 0f
        for (i in 0 until total) {
            val ch = text.substring(i, i + 1)
            val curX = fillPaint.measureText(text, 0, i + 1)
            val cw = curX - prevX
            if (cw > 0f && !ch[0].isWhitespace()) {
                val window = windows.getOrNull(i)
                val wave = if (window != null) {
                    BetterLyricsMotion.letterWave(
                        pos,
                        word.startMs + window.delayMs.toLong(),
                        max(window.durationMs.toLong(), 1L),
                        longWord,
                    )
                } else {
                    BetterLyricsMotion.LetterWave(0f, 1f)
                }
                val cx = x + prevX + cw / 2f
                val charRatio = (i + 0.5f) / total
                val hl = when {
                    pos < word.startMs -> 0f
                    pos >= word.endMs -> 1f
                    charRatio <= edges[0] -> 1f
                    charRatio >= edges[1] -> 0f
                    else -> ((edges[1] - charRatio) / max(edges[1] - edges[0], 0.0001f)).coerceIn(0f, 1f)
                }
                canvas.save()
                canvas.translate(cx, baseline)
                canvas.scale(wave.swell, wave.swell)
                canvas.translate(-cx, -baseline - wave.liftEm * fontPx)
                if (outline) drawOutlineText(canvas, ch, x + prevX, baseline, lineAlpha, outlineW)
                fillPaint.shader = null
                fillPaint.color = Color.argb((0.3f * lineAlpha * 255f).roundToInt().coerceIn(0, 255), 255, 255, 255)
                canvas.drawText(ch, x + prevX, baseline, fillPaint)
                if (hl > 0f) {
                    fillPaint.color = Color.argb((hl * lineAlpha * 255f).roundToInt().coerceIn(0, 255), 255, 255, 255)
                    canvas.drawText(ch, x + prevX, baseline, fillPaint)
                }
                canvas.restore()
            }
            prevX = curX
        }
    }

    private fun drawOutlineText(canvas: Canvas, text: String, x: Float, baseline: Float, lineAlpha: Float, w: Float) {
        outlinePaint.textSize = fillPaint.textSize
        outlinePaint.color = Color.argb((0.60f * lineAlpha * 255f).roundToInt().coerceIn(0, 255), 0, 0, 0)
        outlinePaint.shader = null
        // 8 copies autour du texte (contour Better Lyrics : 0,0426 em, 60 % noir)
        for (dy in intArrayOf(-1, 0, 1)) {
            for (dx in intArrayOf(-1, 0, 1)) {
                if (dx == 0 && dy == 0) continue
                val ox = if (dx != 0 && dy != 0) w * 0.7071f * dx else w * dx
                val oy = if (dx != 0 && dy != 0) w * 0.7071f * dy else w * dy
                canvas.drawText(text, x + ox, baseline + oy, outlinePaint)
            }
        }
    }

    private fun drawHighlight(canvas: Canvas, text: String, x: Float, baseline: Float, alpha: Float) {
        fillPaint.shader = null
        fillPaint.color = Color.argb((alpha.coerceIn(0f, 1f) * 255f).roundToInt(), 255, 255, 255)
        canvas.drawText(text, x, baseline, fillPaint)
    }

    /** Balayage doux d'un mot ou de ses syllabes (bord 10 %, durée 1,6 ×). */
    private fun drawSweep(
        canvas: Canvas,
        word: LyricWord,
        displayText: String,
        x: Float,
        baseline: Float,
        fontPx: Float,
        lineAlpha: Float,
        pos: Long,
        rm: Boolean,
    ) {
        val parts = word.parts.filter { it.timed }
        if (parts.isNotEmpty() && parts.size > 1) {
            // Syllabes : chaque fragment daté a son propre balayage.
            var offset = 0
            val full = word.parts.joinToString("") { it.text }
            if (full == displayText) {
                for (part in word.parts) {
                    val px = x + fillPaint.measureText(full.substring(0, offset.coerceIn(0, full.length)))
                    val pw = fillPaint.measureText(part.text)
                    offset += part.text.length
                    if (pw <= 0f) continue
                    val s = if (part.timed) part.startMs else word.startMs
                    val e = if (part.timed) part.endMs else word.endMs
                    sweepSegment(canvas, part.text, px, baseline, pw, fontPx, lineAlpha, pos, s, e, rm)
                }
                return
            }
        }
        val w = fillPaint.measureText(displayText)
        sweepSegment(canvas, displayText, x, baseline, w, fontPx, lineAlpha, pos, word.startMs, word.endMs, rm)
    }

    private fun sweepSegment(
        canvas: Canvas,
        text: String,
        x: Float,
        baseline: Float,
        width: Float,
        fontPx: Float,
        lineAlpha: Float,
        pos: Long,
        startMs: Long,
        endMs: Long,
        rm: Boolean,
    ) {
        if (pos < startMs || width <= 0f) return
        if (rm || pos >= endMs || endMs <= startMs) {
            drawHighlight(canvas, text, x, baseline, lineAlpha)
            return
        }
        val edges = BetterLyricsMotion.sweepEdges(pos, startMs, endMs)
        val e0 = edges[0].coerceIn(0f, 1.5f)
        val e1 = edges[1].coerceIn(0f, 1.5f)
        if (e1 <= 0f) return
        val fullEnd = min(e0, 1f) * width
        val softEnd = min(e1, 1f) * width
        canvas.save()
        canvas.clipRect(x, baseline - fontPx * 1.25f, x + min(width, softEnd) + 1f, baseline + fontPx * 0.45f)
        fillPaint.shader = if (softEnd > fullEnd + 0.5f) {
            LinearGradient(
                x + fullEnd, baseline, x + softEnd, baseline,
                intArrayOf(Color.WHITE, Color.WHITE, Color.TRANSPARENT),
                floatArrayOf(0f, 0.001f, 1f),
                Shader.TileMode.CLAMP,
            )
        } else {
            null
        }
        fillPaint.color = Color.argb((lineAlpha.coerceIn(0f, 1f) * 255f).roundToInt(), 255, 255, 255)
        canvas.drawText(text, x, baseline, fillPaint)
        fillPaint.shader = null
        canvas.restore()
    }

    // ------------------------------------------------------- mode édition

    private fun drawEditChrome(canvas: Canvas, settings: OverlaySettings) {
        ringPaint.color = ACCENT
        ringPaint.strokeWidth = 2f
        val inset = 1.5f
        canvas.drawRoundRect(inset, inset, logicalW - inset, logicalH - inset, settings.radius, settings.radius, ringPaint)
        // Poignée en bas à droite
        val handle = 14f
        val hx = logicalW - 10f
        val hy = logicalH - 10f
        canvas.save()
        canvas.rotate(45f, hx, hy)
        bgPaint.color = ACCENT
        canvas.drawRect(hx - handle / 2f, hy - handle / 2f, hx + handle / 2f, hy + handle / 2f, bgPaint)
        canvas.restore()
        // Bandeau d'aide
        val banner = "Mode édition · glisser : déplacer · coins : redimensionner · pincer : taille"
        fillPaint.textSize = 13f
        fillPaint.maskFilter = null
        fillPaint.shader = null
        val tw = fillPaint.measureText(banner)
        val bh = 22f
        val bw = tw + 20f
        val bx = (logicalW - bw) / 2f
        val by = 8f
        bgPaint.color = Color.argb(225, 10, 10, 18)
        canvas.drawRoundRect(bx, by, bx + bw, by + bh, 8f, 8f, bgPaint)
        fillPaint.color = ACCENT
        val fm = fillPaint.fontMetrics
        canvas.drawText(banner, bx + 10f, by + bh / 2f - (fm.ascent + fm.descent) / 2f, fillPaint)
    }

    override fun onTouchEvent(event: MotionEvent): Boolean {
        val snap = lastSnapshot
        if (snap == null || !snap.settings.editMode) return false
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                lastTouchX = event.x
                lastTouchY = event.y
                val localX = event.x / scale
                val localY = event.y / scale
                val nearHandle = localX >= logicalW - 48f && localY >= logicalH - 48f
                touchMode = if (nearHandle) 2 else 1
                lastSpan = 0f
                return true
            }
            MotionEvent.ACTION_POINTER_DOWN -> {
                if (event.pointerCount >= 2) {
                    lastSpan = distanceBetween(event, 0, 1)
                    touchMode = 3
                }
                return true
            }
            MotionEvent.ACTION_MOVE -> {
                if (touchMode == 3 && event.pointerCount >= 2) {
                    val span = distanceBetween(event, 0, 1)
                    if (lastSpan > 1f && span > 1f) {
                        val factor = (span / lastSpan).coerceIn(0.85f, 1.18f)
                        if (abs(factor - 1f) > 0.004f) {
                            editCallbacks?.onFontScale(factor)
                            lastSpan = span
                        }
                    }
                    return true
                }
                val dx = (event.x - lastTouchX) / scale
                val dy = (event.y - lastTouchY) / scale
                lastTouchX = event.x
                lastTouchY = event.y
                if (touchMode == 1 && (abs(dx) > 0.05f || abs(dy) > 0.05f)) {
                    editCallbacks?.onMoveBy(dx, dy)
                } else if (touchMode == 2 && (abs(dx) > 0.05f || abs(dy) > 0.05f)) {
                    editCallbacks?.onResizeBy(dx, dy)
                }
                return true
            }
            MotionEvent.ACTION_POINTER_UP, MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> {
                touchMode = 0
                lastSpan = 0f
                if (event.actionMasked == MotionEvent.ACTION_UP) performClick()
                return true
            }
        }
        return false
    }

    override fun performClick(): Boolean {
        super.performClick()
        return true
    }

    private fun distanceBetween(event: MotionEvent, a: Int, b: Int): Float {
        val dx = event.getX(a) - event.getX(b)
        val dy = event.getY(a) - event.getY(b)
        return kotlin.math.hypot(dx, dy)
    }

    private fun dp(value: Float): Float = value * density

    companion object {
        private val KARAOKE_EASE: (Float) -> Float = BetterLyricsMotion.cubicBezier(0.2f, 0f, 0f, 1f)
        private const val ACCENT = 0xFF8CE99A.toInt()

        @Suppress("unused")
        private fun TypedValueUnused() = TypedValue()
    }
}
