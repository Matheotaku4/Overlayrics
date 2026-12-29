package io.github.matheotaku4.overlayrics.overlay

import kotlin.math.abs
import kotlin.math.floor
import kotlin.math.ln
import kotlin.math.max
import kotlin.math.min
import kotlin.math.sin

/**
 * Modèle d'animation « Better Lyrics » du bureau (Braccato + thème par défaut
 * de Better Lyrics), porté sur Android depuis la référence JavaScript
 * `site/app.js` (constantes et formules identiques) :
 *
 * - balayage doux par mot (bord 10 %, durée 1,6 × le mot) ;
 * - halo blanc 50 % (0,8 rem → 0 sur max(1,2 s, 1,2 × durée)) ;
 * - oscillation du mot actif (× 1,025, translation 5 %, 1 s) et vague de
 *   lettres en cascade (0,9 s, soulèvement 6 %, retombée 5 %, note longue
 *   grossie × 1,08) ;
 * - focus des lignes voisines (opacités 1 / 0,9 / 0,73 / 0,48 / 0,25, avant
 *   1 / 0,78 / 0,45 / 0,21, échelle 0,95 ↔ 1 en 166 ms, transitions 360 ms) ;
 * - défilement chronométré par ligne (≈ 825 ms pour la ligne active, ease
 *   cubic-bezier(0.86, 0, 0.2, 1)), cible à 37 % (40 % en Panneau), 0,5 s
 *   d'avance et 0,54 s d'anticipation.
 *
 * Toutes les fonctions sont pures et testables sur JVM (`MotionTest`).
 */
object BetterLyricsMotion {
    // ------------------------------------------------------------- constantes
    const val LINE_SCALE_MS = 166L
    const val FOCUS_TRANSITION_MS = 360L
    const val SWIPE_LEAD_RATIO = 0.1f
    const val SWIPE_DURATION_RATIO = 1.6f
    const val SWIPE_START_FROM = -0.2f
    const val SWIPE_END_FROM = -0.1f
    const val SWIPE_START_TO = 1.4f
    const val SWIPE_END_TO = 1.5f
    const val GLOW_ALPHA = 0.5f
    const val GLOW_MIN_MS = 1200L
    const val GLOW_DURATION_RATIO = 1.2f
    val GLOW_RADIUS_FROM_EM = 0.8f / 3f
    const val WOBBLE_MS = 1000L
    const val WOBBLE_PEAK_OFFSET = 0.125f
    const val WOBBLE_SETTLE_OFFSET = 0.75f
    const val WOBBLE_TRANSLATE_EM = 0.05f
    const val WOBBLE_SCALE_X = 1.025f
    const val LETTER_WAVE_DURATION_MS = 900L
    const val LETTER_WAVE_CREST_OFFSET = 0.4f
    const val LETTER_LIFT_EM = 0.06f
    const val LETTER_LIFT_SETTLE_EM = 0.05f
    const val LETTER_WAVE_EMPHASIS = 1.08f
    const val LONG_NOTE_MS = 1500L
    const val HIGHLIGHT_FADE_IN_MS = 330L
    const val HIGHLIGHT_FADE_OUT_MS = 500L
    const val SCROLL_BASE_MS = 750L
    const val SCROLL_ABOVE_PER_LINE_MS = 20L
    const val SCROLL_ABOVE_MAX_LINES = 6
    const val SCROLL_BELOW_LOG_MS = 80L
    const val SCROLL_BELOW_PER_LINE_MS = 20L
    const val EARLY_SCROLL_CONSIDER_MS = 540L
    const val LYRIC_ENDING_THRESHOLD_MS = 500L
    const val SCROLL_DEADBAND_PX = 2f
    const val SCROLL_TARGET_RATIO = 0.37f
    const val PANEL_TARGET_RATIO = 0.40f
    const val SCROLL_TIMING_OFFSET_MS = 500L
    const val INSTRUMENTAL_PERIOD_MS = 1100L
    const val INSTRUMENTAL_GAP_MS = 6000L
    const val REST_SCALE = 0.95f

    const val FOCUS_BLUR_REF_FONT_PX = 40f
    const val FOCUS_BLUR_MAX_PX = 6.25f

    val FOCUS_OPACITY = floatArrayOf(1.0f, 0.9f, 0.73f, 0.48f, 0.25f)
    val FOCUS_BLUR = floatArrayOf(0f, 0f, 0f, 0.4f, 1.0f)
    val FOCUS_OPACITY_BEFORE = floatArrayOf(1.0f, 0.78f, 0.45f, 0.21f)

    // ------------------------------------------------------------------ easings

    /** Courbe `cubic-bezier(x1, y1, x2, y2)` : évalue y pour un x dans [0, 1]. */
    fun cubicBezier(x1: Float, y1: Float, x2: Float, y2: Float): (Float) -> Float {
        val ax = 1.0 - 3.0 * x2 + 3.0 * x1
        val bx = 3.0 * x2 - 6.0 * x1
        val cx = 3.0 * x1
        val ay = 1.0 - 3.0 * y2 + 3.0 * y1
        val by = 3.0 * y2 - 6.0 * y1
        val cy = 3.0 * y1
        fun sampleX(t: Double): Double = ((ax * t + bx) * t + cx) * t
        fun sampleY(t: Double): Double = ((ay * t + by) * t + cy) * t
        fun sampleDX(t: Double): Double = (3.0 * ax * t + 2.0 * bx) * t + cx
        return { xIn ->
            val x = xIn.toDouble()
            if (x <= 0.0) {
                0f
            } else if (x >= 1.0) {
                1f
            } else {
                var t = x
                var solved = false
                var result = 0.0
                for (i in 0 until 8) {
                    val err = sampleX(t) - x
                    if (abs(err) < 1e-7) {
                        result = sampleY(t)
                        solved = true
                        break
                    }
                    val d = sampleDX(t)
                    if (abs(d) < 1e-6) break
                    val next = t - err / d
                    if (next < 0.0 || next > 1.0) break
                    t = next
                }
                if (!solved) {
                    var lo = 0.0
                    var hi = 1.0
                    t = x
                    for (i in 0 until 30) {
                        val v = sampleX(t)
                        if (abs(v - x) < 1e-7) break
                        if (v < x) lo = t else hi = t
                        t = (lo + hi) * 0.5
                    }
                    result = sampleY(t)
                }
                result.toFloat()
            }
        }
    }

    /** `ease` de CSS (`cubic-bezier(0.25, 0.1, 0.25, 1)`). */
    val EASE: (Float) -> Float = cubicBezier(0.25f, 0.1f, 0.25f, 1.0f)

    /** `ease-in-out` de CSS (`cubic-bezier(0.42, 0, 0.58, 1)`). */
    val EASE_IN_OUT: (Float) -> Float = cubicBezier(0.42f, 0f, 0.58f, 1f)

    /** Défilement Better Lyrics (`cubic-bezier(0.86, 0, 0.2, 1)`). */
    val SCROLL_EASE: (Float) -> Float = cubicBezier(0.86f, 0f, 0.2f, 1f)

    fun ease(x: Float): Float = EASE(x)

    fun easeInOut(x: Float): Float = EASE_IN_OUT(x)

    fun scrollEase(x: Float): Float = SCROLL_EASE(x)

    // -------------------------------------------------------------- focus lines

    /** Interpolation linéaire dans une liste de valeurs indexée par la distance. */
    fun focusListAt(list: FloatArray, distance: Float): Float {
        val last = list.size - 1
        if (distance <= 0f) return list[0]
        val whole = floor(distance).toInt()
        if (whole >= last) return list[last]
        val frac = distance - whole
        return list[whole] + (list[whole + 1] - list[whole]) * frac
    }

    data class FocusLook(val opacity: Float, val blurPx: Float, val scale: Float)

    /**
     * Apparence d'une ligne à `distance` lignes de la ligne active (négatif =
     * ligne déjà chantée). `fontPx` est la taille de police en pixels de la
     * zone de paroles (40 px = référence du flou).
     */
    fun focusLook(distance: Float, fontPx: Float): FocusLook {
        val d = abs(distance)
        val whole = floor(d)
        val frac = EASE_IN_OUT(d - whole)
        val eased = whole + frac
        val opacityList = if (distance < 0f) FOCUS_OPACITY_BEFORE else FOCUS_OPACITY
        val opacity = focusListAt(opacityList, eased).coerceIn(0f, 1f)
        val blurUnits = max(focusListAt(FOCUS_BLUR, eased), 0f)
        val blur = min(
            blurUnits * max(fontPx / FOCUS_BLUR_REF_FONT_PX, 0.5f),
            FOCUS_BLUR_MAX_PX,
        )
        return FocusLook(opacity = opacity, blurPx = blur, scale = if (d < 1e-6f) 1f else REST_SCALE)
    }

    // --------------------------------------------------------------- word effects

    /**
     * Bords du balayage d'un mot (en largeurs du mot) : commence 10 % avant le
     * mot et dure 1,6 × sa durée ; le bord est doux (de `e0` à `e1`).
     */
    fun sweepEdges(tMs: Long, startMs: Long, endMs: Long): FloatArray {
        val dur = max(endMs - startMs, 0L)
        if (dur <= 0L) {
            return if (tMs >= startMs) {
                floatArrayOf(SWIPE_START_TO, SWIPE_END_TO)
            } else {
                floatArrayOf(SWIPE_START_FROM, SWIPE_END_FROM)
            }
        }
        val swipe = dur * SWIPE_DURATION_RATIO.toDouble()
        val p = ((tMs - startMs + dur * SWIPE_LEAD_RATIO) / swipe).toFloat().coerceIn(0f, 1f)
        val e0 = SWIPE_START_FROM + (SWIPE_START_TO - SWIPE_START_FROM) * p
        val e1 = SWIPE_END_FROM + (SWIPE_END_TO - SWIPE_END_FROM) * p
        return floatArrayOf(e0, e1)
    }

    /** Fondu d'apparition (330 ms, `ease`) à partir de `startMs`. */
    fun fadeIn(tMs: Long, startMs: Long): Float {
        val elapsed = tMs - startMs
        if (elapsed <= 0L) return 0f
        return EASE((elapsed.toDouble() / HIGHLIGHT_FADE_IN_MS).toFloat()).coerceIn(0f, 1f)
    }

    /** Fondu de sortie (500 ms, `ease`) : 1 au début, 0 après 500 ms. */
    fun fadeOut(elapsedMs: Long): Float {
        if (elapsedMs <= 0L) return 1f
        if (elapsedMs >= HIGHLIGHT_FADE_OUT_MS) return 0f
        return (1f - EASE((elapsedMs.toDouble() / HIGHLIGHT_FADE_OUT_MS).toFloat())).coerceIn(0f, 1f)
    }

    /**
     * Rayon du halo en em : 0,8 rem (0,8 / 3 em) au début du mot, décroît
     * jusqu'à 0 sur `max(1,2 s, 1,2 × durée)`.
     */
    fun glowRadiusEm(tMs: Long, startMs: Long, endMs: Long): Float {
        val dur = max(endMs - startMs, 0L)
        val glowDur = max(GLOW_MIN_MS.toDouble(), GLOW_DURATION_RATIO.toDouble() * dur)
        val elapsed = tMs - startMs
        if (elapsed <= 0L) return GLOW_RADIUS_FROM_EM
        if (elapsed >= glowDur) return 0f
        return GLOW_RADIUS_FROM_EM * (1f - EASE((elapsed / glowDur).toFloat()))
    }

    data class Wobble(val translateEm: Float, val scaleX: Float)

    /**
     * Oscillation du mot actif : translation 0,05 em et échelle X 1,025 (pic à
     * 12,5 %, retour à 0 à 75 %), durée 1 s.
     */
    fun wobble(tMs: Long, startMs: Long): Wobble {
        val elapsed = tMs - startMs
        if (elapsed <= 0L || elapsed >= WOBBLE_MS) return Wobble(0f, 1f)
        val p = EASE((elapsed.toDouble() / WOBBLE_MS).toFloat())
        val amp = WOBBLE_SCALE_X - 1f
        if (p < WOBBLE_PEAK_OFFSET) {
            val k = p / WOBBLE_PEAK_OFFSET
            return Wobble(WOBBLE_TRANSLATE_EM * k, 1f + amp * k)
        }
        if (p < WOBBLE_SETTLE_OFFSET) {
            val k = EASE_IN_OUT((p - WOBBLE_PEAK_OFFSET) / (WOBBLE_SETTLE_OFFSET - WOBBLE_PEAK_OFFSET))
            val inv = 1f - k
            return Wobble(WOBBLE_TRANSLATE_EM * inv, 1f + amp * inv)
        }
        return Wobble(0f, 1f)
    }

    data class LetterWave(val liftEm: Float, val swell: Float)

    /**
     * Vague d'une lettre : soulèvement jusqu'à 6 % à 40 % de la durée, puis
     * retombée à 5 % ; une note longue (> 1,5 s) grossit la lettre × 1,08 au
     * passage du pic. `liftEm` est positif vers le haut.
     */
    fun letterWave(tMs: Long, waveStartMs: Long, waveDurationMs: Long, longWord: Boolean): LetterWave {
        val elapsed = tMs - waveStartMs
        if (elapsed <= 0L) return LetterWave(0f, 1f)
        val p = (elapsed.toDouble() / max(waveDurationMs, 1L)).toFloat().coerceIn(0f, 1f)
        val emph = LETTER_WAVE_EMPHASIS - 1f
        if (p < LETTER_WAVE_CREST_OFFSET) {
            val k = EASE_IN_OUT(p / LETTER_WAVE_CREST_OFFSET)
            return LetterWave(LETTER_LIFT_EM * k, if (longWord) 1f + emph * k else 1f)
        }
        val k = EASE_IN_OUT((p - LETTER_WAVE_CREST_OFFSET) / (1f - LETTER_WAVE_CREST_OFFSET))
        return LetterWave(
            LETTER_LIFT_EM + (LETTER_LIFT_SETTLE_EM - LETTER_LIFT_EM) * k,
            if (longWord) 1f + emph * (1f - k) else 1f,
        )
    }

    data class WaveWindow(val delayMs: Float, val durationMs: Float)

    /**
     * Décalage et durée de la vague de chaque lettre : la vague suit la
     * progression du balayage (chaque lettre monte quand le balayage l'atteint).
     * Sans balayage valide, les lettres sont réparties sur la durée du mot.
     */
    fun planLetterWave(
        letterCount: Int,
        wordDurationMs: Long,
        swipeDurationMs: Float,
        swipeLeadMs: Float,
        floatDurationMs: Long,
    ): List<WaveWindow> {
        if (letterCount <= 0) return emptyList()
        val floatDur = floatDurationMs.toFloat()
        if (swipeDurationMs <= 0f || floatDurationMs <= 0L) {
            val wordDur = max(wordDurationMs, 0L)
            return List(letterCount) { i ->
                WaveWindow(delayMs = wordDur * i / letterCount.toFloat(), durationMs = floatDur)
            }
        }
        val endSpan = SWIPE_END_TO - SWIPE_END_FROM
        val startSpan = SWIPE_START_TO - SWIPE_START_FROM
        fun timeWhenEndReaches(v: Float): Float = swipeDurationMs * (v - SWIPE_END_FROM) / endSpan
        fun timeWhenStartReaches(v: Float): Float = swipeDurationMs * (v - SWIPE_START_FROM) / startSpan
        val rise = floatDur * LETTER_WAVE_CREST_OFFSET
        return List(letterCount) { i ->
            val begin = timeWhenEndReaches(i.toFloat() / letterCount).coerceIn(0f, swipeDurationMs)
            val finish = timeWhenStartReaches((i + 1).toFloat() / letterCount).coerceIn(0f, swipeDurationMs)
            val windowDuration = max(finish - begin, 1f)
            val touched = begin - swipeLeadMs
            if (windowDuration > rise) {
                WaveWindow(delayMs = touched, durationMs = windowDuration / LETTER_WAVE_CREST_OFFSET)
            } else {
                WaveWindow(delayMs = touched + windowDuration - rise, durationMs = floatDur)
            }
        }
    }

    /** Échelle d'un des trois points instrumentaux (0,72 à 1,10), décalés de 0,55 rad. */
    fun instrumentalDot(tMs: Long, index: Int): Float {
        val phase = (tMs.toDouble() / INSTRUMENTAL_PERIOD_MS) * Math.PI * 2.0 - index * 0.55
        val wave = 0.5 + 0.5 * sin(phase)
        return (0.72 + 0.38 * wave * wave).toFloat()
    }

    // ------------------------------------------------------------------ scroll

    /**
     * Durée de défilement d'une ligne, en ms (tronquée) : ~825 ms pour la ligne
     * active, formule logarithmique sous elle, +20 ms par ligne au-dessus
     * (plafonné à 6 lignes) en mouvement réduit désactivé.
     */
    fun scrollDurationMs(role: String, absRelative: Int, differential: Boolean): Long =
        scrollDurationDouble(role, absRelative, differential).toLong()

    private fun scrollDurationDouble(role: String, absRelative: Int, differential: Boolean): Double {
        fun trailing(i: Int): Double =
            SCROLL_BASE_MS + ln(i + 2.0) * SCROLL_BELOW_LOG_MS + (i + 1) * SCROLL_BELOW_PER_LINE_MS
        if (!differential) return trailing(absRelative)
        return when (role) {
            "active" -> trailing(0)
            "above" -> SCROLL_BASE_MS + min(absRelative, SCROLL_ABOVE_MAX_LINES) * SCROLL_ABOVE_PER_LINE_MS.toDouble()
            else -> trailing(absRelative)
        }
    }

    /** Côté de défilement d'une ligne relative à la ligne active. */
    fun scrollSide(relativeIndex: Int, deltaPx: Float): String {
        val scrollsUp = deltaPx < 0f
        return when {
            relativeIndex < 0 -> if (scrollsUp) "below" else "above"
            relativeIndex > 0 -> if (scrollsUp) "above" else "below"
            else -> "active"
        }
    }

    /**
     * Écartement des durées quand le défilement est interrompu : les lignes
     * restent solidaires (`step / distance`), 1 quand le défilement continue.
     */
    fun staggerScale(stepPx: Float, deltaPx: Float, continuesEngineScroll: Boolean): Float {
        if (continuesEngineScroll) return 1f
        val distance = abs(deltaPx)
        if (distance <= 1e-4f) return 1f
        return (stepPx / distance).coerceIn(0f, 1f)
    }

    data class ScrollLine(val top: Float, val height: Float)

    data class ScrollTiming(val lineIndex: Int, val role: String, val durationMs: Long)

    /**
     * Plan des courbes de défilement par ligne (translation additive) pour un
     * déplacement `fromTop → toTop` de la ligne active.
     */
    fun planLineScroll(
        lines: List<ScrollLine>,
        activeIndex: Int,
        fromTop: Float,
        toTop: Float,
        viewportH: Float,
        differentialEffects: Boolean,
        continuesEngineScroll: Boolean,
        forceFullStagger: Boolean = false,
    ): List<ScrollTiming> {
        if (activeIndex < 0 || activeIndex >= lines.size) return emptyList()
        val delta = toTop - fromTop
        val active = lines[activeIndex]
        var step: Float? = null
        for (j in intArrayOf(activeIndex - 1, activeIndex + 1)) {
            if (j in lines.indices) {
                val d = abs(active.top - lines[j].top)
                step = if (step == null) d else min(step, d)
            }
        }
        val stepFinal = step ?: active.height
        val scale = if (forceFullStagger) 1f else staggerScale(stepFinal, delta, continuesEngineScroll)
        val activeDuration = scrollDurationDouble("active", 0, differentialEffects)
        val visibleTop = min(fromTop, toTop)
        val visibleBottom = max(fromTop, toTop) + viewportH
        val out = ArrayList<ScrollTiming>(lines.size)
        for (i in lines.indices) {
            val line = lines[i]
            if (!(line.top + line.height >= visibleTop && line.top <= visibleBottom)) continue
            val relative = i - activeIndex
            val role = scrollSide(relative, delta)
            val raw = scrollDurationDouble(role, abs(relative), differentialEffects)
            out.add(
                ScrollTiming(
                    lineIndex = i,
                    role = role,
                    durationMs = (activeDuration + (raw - activeDuration) * scale).toLong(),
                ),
            )
        }
        return out
    }

    data class LineTiming(val startMs: Long, val durationMs: Long, val top: Float, val height: Float)

    /**
     * Lignes « suivies » à l'horloge de défilement : lignes commencées (moins
     * l'anticipation) et pas encore terminées, ou commençant avant la suivante.
     */
    fun focusedLines(timings: List<LineTiming>, scrollTimeMs: Long, earlyMs: Long): List<Int> {
        val out = ArrayList<Int>()
        for (i in timings.indices) {
            val line = timings[i]
            val nextStart = if (i + 1 < timings.size) timings[i + 1].startMs else Long.MAX_VALUE
            if (scrollTimeMs >= line.startMs - earlyMs &&
                (scrollTimeMs < nextStart || scrollTimeMs < line.startMs + line.durationMs)
            ) {
                out.add(i)
            }
        }
        return out
    }

    data class ScrollDecision(
        val lead: Int,
        val followed: List<Int>,
        val sung: List<Int>,
        val anchor: Int,
        val toScrollTop: Float,
    )

    /**
     * Cible de défilement : la ligne active est placée à `targetRatio` de la
     * hauteur visible (37 %, 40 % en Panneau), sans jamais dépasser les bornes
     * de la ligne d'ancrage (la dernière ligne chantée).
     */
    fun computeScrollDecision(
        timings: List<LineTiming>,
        viewportH: Float,
        targetRatio: Float,
        scrollTimeMs: Long,
        earlyMs: Long,
        endingMs: Long,
    ): ScrollDecision? {
        if (timings.isEmpty()) return null
        val focused = focusedLines(timings, scrollTimeMs, earlyMs)
        val followed = if (focused.isNotEmpty()) focused else listOf(0)
        val lead = followed.last()
        val sung = followed.filterIndexed { k, idx ->
            k == followed.size - 1 || scrollTimeMs < timings[idx].startMs + timings[idx].durationMs - endingMs
        }
        if (sung.isEmpty()) return null
        var anchorLine: Int? = null
        for (k in sung.indices.reversed()) {
            val idx = sung[k]
            val line = timings[idx]
            if (line.startMs <= scrollTimeMs && scrollTimeMs < line.startMs + line.durationMs) {
                anchorLine = idx
                break
            }
        }
        if (anchorLine == null) {
            for (k in sung.indices.reversed()) {
                if (timings[sung[k]].startMs <= scrollTimeMs) {
                    anchorLine = sung[k]
                    break
                }
            }
        }
        if (anchorLine == null) anchorLine = sung[0]
        val first = timings[sung.first()]
        val last = timings[sung.last()]
        val anchor = timings[anchorLine]
        fun clampToLineBounds(scrollTop: Float, line: LineTiming): Float =
            min(max(scrollTop, line.top + line.height - viewportH), line.top)
        var sum = 0f
        for (idx in sung) sum += timings[idx].top + timings[idx].height * 0.5f
        val averageCentre = sum / sung.size
        val targetOffset = viewportH * targetRatio
        val showingLast = clampToLineBounds(averageCentre - targetOffset, last)
        val showingFirstTop = min(showingLast, first.top)
        val toScrollTop = clampToLineBounds(showingFirstTop, anchor)
        return ScrollDecision(lead, followed, sung, anchorLine, toScrollTop)
    }
}

/**
 * Courbes de translation additives d'une ligne (le défilement de chaque ligne
 * est la somme de ses courbes en cours ; une nouvelle cible repart de la
 * position courante sans à-coup).
 */
class ScrollCurves {
    private data class Curve(val startMs: Long, val durMs: Float, val fromPx: Float, val easing: (Float) -> Float)

    private var list = ArrayList<Curve>()

    fun add(nowMs: Long, deltaPx: Float, durationMs: Float, easing: (Float) -> Float) {
        list = ArrayList(list.filter { it.startMs + it.durMs > nowMs })
        list.add(Curve(nowMs, max(durationMs, 0f), deltaPx, easing))
    }

    fun prune(nowMs: Long) {
        list = ArrayList(list.filter { it.startMs + it.durMs > nowMs })
    }

    fun clear() {
        list.clear()
    }

    fun offset(nowMs: Long): Float {
        var sum = 0f
        for (c in list) {
            if (nowMs >= c.startMs && nowMs < c.startMs + c.durMs) {
                val p = min((nowMs - c.startMs) / c.durMs, 1f)
                sum += c.fromPx * (1f - c.easing(p))
            }
        }
        return sum
    }

    fun active(nowMs: Long): Boolean = list.any { nowMs >= it.startMs && nowMs < it.startMs + it.durMs }
}

/**
 * Transition interruptible d'une valeur (échelle, opacité…) : une nouvelle
 * cible repart de la valeur courante ; mêmes règles que le bureau.
 */
class Transition(
    from: Float = 0f,
    to: Float = from,
    var startMs: Long = 0L,
    var durMs: Float = 0f,
    var easing: (Float) -> Float = BetterLyricsMotion.EASE,
) {
    var from: Float = from
    var to: Float = to

    fun value(nowMs: Long): Float {
        if (durMs <= 0f) return to
        val p = (nowMs - startMs) / durMs
        if (p <= 0f) return from
        if (p >= 1f) return to
        return from + (to - from) * easing(p)
    }

    fun retarget(target: Float, nowMs: Long, durationMs: Float, easing: (Float) -> Float) {
        if (abs(target - to) < 1e-6f) return
        from = value(nowMs)
        to = target
        startMs = nowMs
        durMs = max(durationMs, 0f)
        this.easing = easing
    }

    fun snap(target: Float) {
        from = target
        to = target
        durMs = 0f
    }
}

/** Transitions de focus d'une ligne : opacité, flou et échelle (166 ms / 360 ms). */
class FocusTransition {
    val opacity = Transition(1f)
    val blur = Transition(0f)
    val scale = Transition(BetterLyricsMotion.REST_SCALE)

    fun snap(look: BetterLyricsMotion.FocusLook) {
        opacity.snap(look.opacity)
        blur.snap(look.blurPx)
        scale.snap(look.scale)
    }

    fun retarget(look: BetterLyricsMotion.FocusLook, nowMs: Long) {
        opacity.retarget(look.opacity, nowMs, BetterLyricsMotion.FOCUS_TRANSITION_MS.toFloat(), BetterLyricsMotion.EASE_IN_OUT)
        blur.retarget(look.blurPx, nowMs, BetterLyricsMotion.FOCUS_TRANSITION_MS.toFloat(), BetterLyricsMotion.EASE_IN_OUT)
        scale.retarget(look.scale, nowMs, BetterLyricsMotion.LINE_SCALE_MS.toFloat(), BetterLyricsMotion.EASE)
    }

    fun look(nowMs: Long): BetterLyricsMotion.FocusLook = BetterLyricsMotion.FocusLook(
        opacity = opacity.value(nowMs).coerceIn(0f, 1f),
        blurPx = max(blur.value(nowMs), 0f),
        scale = scale.value(nowMs).coerceIn(0.5f, 1.2f),
    )
}

// ---------------------------------------------------------------------------
// Ancien modèle (0.x Android) conservé pour les tests et l'aperçu hérités.
// Le rendu actuel utilise BetterLyricsMotion.
// ---------------------------------------------------------------------------

/**
 * Défilement fluide vers l'élément actif : interpolation décélérée sur
 * `durationMs`. `valueAt` est une fonction pure du temps, testable.
 */
class ScrollController(private val durationMs: Long = 450L) {
    private var from = 0f
    private var to = 0f
    private var startAtMs = 0L
    private var animating = false

    val target: Float get() = to

    fun snapTo(index: Float) {
        from = index
        to = index
        animating = false
    }

    fun animateTo(index: Float, nowMs: Long) {
        if (index == to) return
        from = valueAt(nowMs)
        to = index
        startAtMs = nowMs
        animating = true
    }

    fun valueAt(nowMs: Long): Float {
        if (!animating) return to
        val elapsed = nowMs - startAtMs
        if (elapsed >= durationMs) return to
        val t = (elapsed.toFloat() / durationMs).coerceIn(0f, 1f)
        val eased = 1f - (1f - t) * (1f - t)
        return from + (to - from) * eased
    }

    fun isAnimating(nowMs: Long): Boolean = animating && nowMs - startAtMs < durationMs
}

/** Pulsation de la note ♪ des silences instrumentaux (ancien rendu). */
object Pulse {
    const val PERIOD_MS = 1_400.0

    fun alpha(elapsedMs: Long, reduceMotion: Boolean): Float {
        if (reduceMotion) return 0.85f
        val phase = (elapsedMs.coerceAtLeast(0L).toDouble() / PERIOD_MS) * 2.0 * Math.PI
        val wave = 0.5 + 0.5 * sin(phase)
        return (0.45 + 0.55 * wave).toFloat()
    }
}
