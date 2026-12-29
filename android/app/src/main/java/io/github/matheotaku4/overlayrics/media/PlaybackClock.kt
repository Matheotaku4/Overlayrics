package io.github.matheotaku4.overlayrics.media

/**
 * Horloge de lecture monotone : extrapole la position entre deux états du
 * lecteur au rythme de lecture annoncé, fige la position en pause et se recale
 * sur un saut ou un changement de vitesse. Le temps est injecté pour les tests.
 */
class PlaybackClock(private val nowMs: () -> Long) {
    private var playing = false
    private var anchorPosMs = 0L
    private var anchorAtMs = 0L
    private var speed = 1.0
    private var durationMs: Long? = null

    val isPlaying: Boolean get() = playing

    fun reset() {
        playing = false
        anchorPosMs = 0L
        anchorAtMs = nowMs()
        speed = 1.0
        durationMs = null
    }

    /**
     * Met à jour l'horloge depuis un état du lecteur. `reportedSpeed` hors de
     * 0,05..4 est traité comme 1 (lecteurs qui annoncent 0).
     */
    fun update(
        playing: Boolean,
        positionMs: Long,
        reportedSpeed: Float = 1f,
        durationMs: Long? = null,
    ) {
        val now = nowMs()
        val pos = positionMs.coerceAtLeast(0L)
        val sp = if (reportedSpeed.isFinite() && reportedSpeed > 0.05f && reportedSpeed <= 4f) {
            reportedSpeed.toDouble()
        } else {
            1.0
        }
        if (durationMs != null && durationMs > 0) this.durationMs = durationMs
        val predicted = positionAt(now)
        val drift = pos - predicted
        val changedPlay = playing != this.playing
        val changedSpeed = kotlin.math.abs(sp - speed) > 0.01
        if (changedPlay || changedSpeed || kotlin.math.abs(drift) > SEEK_TOLERANCE_MS) {
            anchorPosMs = pos
            anchorAtMs = now
            speed = sp
        }
        this.playing = playing
    }

    fun positionMs(): Long = positionAt(nowMs())

    private fun positionAt(now: Long): Long {
        val raw = if (playing) {
            anchorPosMs + ((now - anchorAtMs).toDouble() * speed).toLong()
        } else {
            anchorPosMs
        }
        val low = raw.coerceAtLeast(0L)
        val dur = durationMs
        return if (dur != null) low.coerceAtMost(dur) else low
    }

    companion object {
        /** Un écart plus grand que cette tolérance est un saut, pas une dérive. */
        const val SEEK_TOLERANCE_MS = 150L
    }
}
