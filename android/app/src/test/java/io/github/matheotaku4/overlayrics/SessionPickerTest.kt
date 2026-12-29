package io.github.matheotaku4.overlayrics

import io.github.matheotaku4.overlayrics.media.SessionCandidate
import io.github.matheotaku4.overlayrics.media.SessionPicker
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class SessionPickerTest {
    private val spotify = SessionCandidate("spotify", playing = false, hasMetadata = true)
    private val youtube = SessionCandidate("youtube", playing = true, hasMetadata = true)
    private val radio = SessionCandidate("radio", playing = true, hasMetadata = false)

    @Test
    fun noSessionGivesNull() {
        assertNull(SessionPicker.pick(emptyList(), currentId = null))
    }

    @Test
    fun playingSessionWithMetadataWins() {
        assertEquals("youtube", SessionPicker.pick(listOf(radio, spotify, youtube), currentId = null)?.id)
    }

    @Test
    fun currentPlayingSessionIsKept() {
        val other = SessionCandidate("other", playing = true, hasMetadata = true)
        assertEquals("spotify", SessionPicker.pick(listOf(other, spotify.copy(playing = true)), currentId = "spotify")?.id)
    }

    @Test
    fun currentPausedSessionGoesBeforeAnotherPausedOne() {
        assertEquals("spotify", SessionPicker.pick(listOf(youtube.copy(playing = false), spotify), currentId = "spotify")?.id)
    }

    @Test
    fun pausedCurrentSessionIsReplacedByPlayingOne() {
        assertEquals("youtube", SessionPicker.pick(listOf(spotify, youtube), currentId = "spotify")?.id)
    }

    @Test
    fun playingSessionWithoutMetadataLosesToPausedSessionWithMetadata() {
        assertEquals("spotify", SessionPicker.pick(listOf(radio, spotify), currentId = null)?.id)
    }

    @Test
    fun sessionsWithoutMetadataAreIgnored() {
        assertNull(SessionPicker.pick(listOf(radio), currentId = null))
        assertEquals("youtube", SessionPicker.pick(listOf(radio, youtube), currentId = null)?.id)
    }

    @Test
    fun preferredPlayerWinsOverCurrentAndOtherPaused() {
        val a = SessionCandidate("app.a", playing = false, hasMetadata = true, packageName = "app.a")
        val b = SessionCandidate("app.b", playing = true, hasMetadata = true, packageName = "app.b")
        // Le lecteur préféré en pause l'emporte sur un autre lecteur en pause.
        assertEquals("app.a", SessionPicker.pick(listOf(a, b.copy(playing = false)), currentId = "app.b", preferredPlayer = "app.a")?.id)
        // Mais pas sur un autre lecteur qui joue réellement.
        assertEquals("app.b", SessionPicker.pick(listOf(a, b), currentId = "app.b", preferredPlayer = "app.a")?.id)
        // Préféré qui joue : prioritaire.
        assertEquals("app.a", SessionPicker.pick(listOf(a.copy(playing = true), b), currentId = "app.b", preferredPlayer = "app.a")?.id)
        // Préféré sans morceau : ignoré.
        assertEquals("app.b", SessionPicker.pick(listOf(a.copy(hasMetadata = false), b), currentId = null, preferredPlayer = "app.a")?.id)
        // Préféré absent : comportement normal.
        assertEquals("app.b", SessionPicker.pick(listOf(a, b), currentId = null, preferredPlayer = "app.zzz")?.id)
    }
}
