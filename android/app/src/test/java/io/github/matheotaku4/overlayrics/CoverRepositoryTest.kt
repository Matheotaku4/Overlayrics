package io.github.matheotaku4.overlayrics

import io.github.matheotaku4.overlayrics.data.CoverRepository
import io.github.matheotaku4.overlayrics.media.TrackInfo
import io.github.matheotaku4.overlayrics.util.BinaryFetcher
import io.github.matheotaku4.overlayrics.util.HttpFetcher
import io.github.matheotaku4.overlayrics.util.HttpResult
import java.io.File
import java.nio.file.Files
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class CoverRepositoryTest {
    private class FakeHttp : HttpFetcher, BinaryFetcher {
        val text = HashMap<String, HttpResult>()
        val binary = HashMap<String, ByteArray>()
        val requested = ArrayList<String>()
        var lastMaxBytes = -1
        override fun get(url: String, headers: Map<String, String>): HttpResult {
            requested.add(url)
            return text[url] ?: HttpResult(404, "")
        }

        override fun getBytes(url: String, maxBytes: Int): ByteArray? {
            requested.add(url)
            lastMaxBytes = maxBytes
            val bytes = binary[url] ?: return null
            return if (bytes.size > maxBytes) null else bytes
        }
    }

    private fun tempDir(): File = Files.createTempDirectory("covers-test").toFile().also { it.deleteOnExit() }

    private val track = TrackInfo("Bohemian Rhapsody", "Queen", "A Night at the Opera", 355_000L)

    @Test
    fun usesPlayerArtworkBytesFirst() {
        val dir = tempDir()
        val http = FakeHttp()
        val repo = CoverRepository(dir, http, http)
        val bytes = byteArrayOf(1, 2, 3, 4)
        val cover = repo.load(track, artUri = null, artBytes = bytes)
        assertNotNull(cover)
        assertEquals("lecteur", cover!!.source)
        assertArrayEquals(bytes, cover.bytes)
        assertNotNull(repo.cached(track))
        // Deuxième appel : servi par le cache, sans réseau.
        http.requested.clear()
        val again = repo.load(track)
        assertArrayEquals(bytes, again!!.bytes)
        assertEquals("cache", again.source)
        assertEquals(0, http.requested.size)
    }

    @Test
    fun readsContentUriThroughLambda() {
        val dir = tempDir()
        val http = FakeHttp()
        val bytes = byteArrayOf(9, 8, 7)
        val repo = CoverRepository(dir, http, http, uriBytes = { uri -> if (uri == "content://art/1") bytes else null })
        val cover = repo.load(track, artUri = "content://art/1")
        assertEquals("lecteur", cover!!.source)
        assertArrayEquals(bytes, cover.bytes)
    }

    @Test
    fun fallsBackToItunesAndUpgradesArtwork() {
        val dir = tempDir()
        val http = FakeHttp()
        val body = """{"results":[
            {"trackName":"Bohemian Rhapsody","artistName":"Queen","trackTimeMillis":354000,"artworkUrl100":"https://img/100x100bb.jpg"},
            {"trackName":"Autre chanson","artistName":"Queen","trackTimeMillis":200000,"artworkUrl100":"https://img/other.jpg"}
        ]}"""
        http.text["https://itunes.apple.com/search?term=Queen+Bohemian+Rhapsody&entity=song&limit=8&media=music"] = HttpResult(200, body)
        val artwork = byteArrayOf(5, 5, 5, 5, 5)
        http.binary["https://img/600x600bb.jpg"] = artwork
        val repo = CoverRepository(dir, http, http)
        val cover = repo.load(track)
        assertNotNull(cover)
        assertEquals("iTunes", cover!!.source)
        assertArrayEquals(artwork, cover.bytes)
        assertTrue(http.requested.contains("https://img/600x600bb.jpg"))
    }

    @Test
    fun fallsBackToMusicBrainzThenCoverArtArchive() {
        val dir = tempDir()
        val http = FakeHttp()
        val mb = """{"recordings":[
            {"title":"Bohemian Rhapsody","score":95,"length":355000,
             "artist-credit":[{"name":"Queen"}],
             "releases":[{"id":"rel-1"}]}
        ]}"""
        val mbUrl = "https://musicbrainz.org/ws/2/recording?query=recording%3A%22Bohemian+Rhapsody%22+AND+artist%3A%22Queen%22&fmt=json&limit=5"
        http.text[mbUrl] = HttpResult(200, mb)
        val artwork = byteArrayOf(4, 4, 4)
        http.binary["https://coverartarchive.org/release/rel-1/front-500"] = artwork
        val repo = CoverRepository(dir, http, http)
        val cover = repo.load(track)
        assertEquals("Cover Art Archive", cover!!.source)
        assertArrayEquals(artwork, cover.bytes)
    }

    @Test
    fun neverFailsWhenNothingFound() {
        val dir = tempDir()
        val http = FakeHttp()
        val repo = CoverRepository(dir, http, http)
        assertNull(repo.load(track))
        assertNull(repo.cached(track))
        assertNull(repo.load(TrackInfo("", "")))
    }

    @Test
    fun rejectsOversizedArtwork() {
        val dir = tempDir()
        val http = FakeHttp()
        http.binary["https://img/player.jpg"] = ByteArray(CoverRepository.MAX_COVER_BYTES + 1)
        val repo = CoverRepository(dir, http, http) { null }
        // Au-delà de MAX_COVER_BYTES, la pochette est refusée et le chargement échoue sans exception.
        assertNull(repo.load(TrackInfo("Inconnu", "Personne"), artUri = "https://img/player.jpg"))
        assertEquals(CoverRepository.MAX_COVER_BYTES, http.lastMaxBytes)
        assertNull(repo.load(TrackInfo("Inconnu2", "Personne"), artUri = "https://img/missing.jpg"))
    }
}
