package io.github.matheotaku4.overlayrics

import io.github.matheotaku4.overlayrics.media.PlaybackClock
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class PlaybackClockTest {
    private var now = 0L
    private val clock = PlaybackClock { now }

    @Test
    fun extrapolatesPositionWhilePlaying() {
        now = 1_000L
        clock.update(playing = true, positionMs = 10_000L, reportedSpeed = 1f, durationMs = 200_000L)
        assertTrue(clock.isPlaying)
        assertEquals(10_000L, clock.positionMs())
        now = 3_500L
        assertEquals(12_500L, clock.positionMs())
    }

    @Test
    fun freezesPositionWhenPaused() {
        now = 0L
        clock.update(playing = true, positionMs = 1_000L)
        now = 2_000L
        clock.update(playing = false, positionMs = 3_000L)
        assertEquals(3_000L, clock.positionMs())
        now = 10_000L
        assertFalse(clock.isPlaying)
        assertEquals(3_000L, clock.positionMs())
    }

    @Test
    fun resumesFromPausedPosition() {
        now = 0L
        clock.update(playing = false, positionMs = 5_000L)
        now = 4_000L
        clock.update(playing = true, positionMs = 5_000L)
        now = 6_000L
        assertEquals(7_000L, clock.positionMs())
    }

    @Test
    fun snapsOnSeek() {
        now = 0L
        clock.update(playing = true, positionMs = 10_000L)
        now = 1_000L
        assertEquals(11_000L, clock.positionMs())
        // Saut de 60 s : l'écart dépasse la tolérance, l'horloge se recale.
        clock.update(playing = true, positionMs = 71_000L)
        assertEquals(71_000L, clock.positionMs())
        now = 1_500L
        assertEquals(71_500L, clock.positionMs())
    }

    @Test
    fun ignoresSmallDrift() {
        now = 0L
        clock.update(playing = true, positionMs = 10_000L)
        now = 2_000L
        // Position prédite 12 000 ; le lecteur annonce 12 100 (écart < 150 ms).
        clock.update(playing = true, positionMs = 12_100L)
        now = 4_000L
        assertEquals(14_000L, clock.positionMs())
    }

    @Test
    fun followsPlaybackSpeed() {
        now = 0L
        clock.update(playing = true, positionMs = 0L, reportedSpeed = 2f)
        now = 1_000L
        assertEquals(2_000L, clock.positionMs())
        clock.update(playing = true, positionMs = 2_000L, reportedSpeed = 0.5f)
        now = 3_000L
        assertEquals(3_000L, clock.positionMs())
    }

    @Test
    fun treatsNonPositiveSpeedAsNormal() {
        now = 0L
        clock.update(playing = true, positionMs = 0L, reportedSpeed = 0f)
        now = 1_000L
        assertEquals(1_000L, clock.positionMs())
    }

    @Test
    fun clampsToDurationAndNeverNegative() {
        now = 0L
        clock.update(playing = true, positionMs = 180_000L, durationMs = 181_000L)
        now = 5_000L
        assertEquals(181_000L, clock.positionMs())
        clock.update(playing = false, positionMs = -50_000L)
        assertEquals(0L, clock.positionMs())
    }

    @Test
    fun resetClearsState() {
        now = 0L
        clock.update(playing = true, positionMs = 50_000L, durationMs = 60_000L)
        clock.reset()
        assertFalse(clock.isPlaying)
        assertEquals(0L, clock.positionMs())
    }
}
