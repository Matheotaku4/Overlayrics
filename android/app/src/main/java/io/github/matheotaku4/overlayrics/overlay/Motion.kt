package io.github.matheotaku4.overlayrics.overlay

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

/** Pulsation de la note ♪ des silences instrumentaux. */
object Pulse {
    const val PERIOD_MS = 1_400.0

    fun alpha(elapsedMs: Long, reduceMotion: Boolean): Float {
        if (reduceMotion) return 0.85f
        val phase = (elapsedMs.coerceAtLeast(0L).toDouble() / PERIOD_MS) * 2.0 * Math.PI
        val wave = 0.5 + 0.5 * kotlin.math.sin(phase)
        return (0.45 + 0.55 * wave).toFloat()
    }
}
