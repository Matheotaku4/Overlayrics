package io.github.matheotaku4.overlayrics

import io.github.matheotaku4.overlayrics.lyrics.LyricsRepository
import io.github.matheotaku4.overlayrics.lyrics.LyricsResult
import io.github.matheotaku4.overlayrics.lyrics.SyncLevel
import io.github.matheotaku4.overlayrics.lyrics.TextMatch
import io.github.matheotaku4.overlayrics.media.TrackInfo
import io.github.matheotaku4.overlayrics.util.HttpResult
import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

class LyricsRepositoryTest {
    @get:Rule
    val tmp = TemporaryFolder()

    private val queen = TrackInfo("Killer Queen", "Queen", "Sheer Heart Attack", 181_000L)
    private val lrclibJson =
        """{"id":1,"trackName":"Killer Queen","artistName":"Queen","albumName":"Sheer Heart Attack","duration":181.0,"instrumental":false,"plainLyrics":"plain","syncedLyrics":"[00:01.00]Line one\n[00:04.00]Line two\n"}"""
    private val lrcSearch = """{"hits":[{"isrc":"GBUM71029606","title":"Killer Queen","artist":"Queen","duration":181.0}]}"""
    private val lrcMeta = """{"title":"Killer Queen","artist":"Queen","album":"Sheer Heart Attack","duration":181.0,"files":{"lrc":"https://lrc.red/s/GBUM71029606.lrc"}}"""
    private val lrcText = "[00:01.00]From lrc.red\n[00:04.00]Second\n"

    private fun cacheDir(): File = File(tmp.root, "lyrics")

    @Test
    fun firstLoadHitsNetworkThenCacheServes() {
        val http = FakeHttp { url, _ ->
            if (url.startsWith("https://lrclib.net/api/get?")) HttpResult(200, lrclibJson) else HttpResult(404, "")
        }
        val repo = LyricsRepository(cacheDir(), http, "1.0.0")
        val first = repo.load(queen)
        assertTrue(first is LyricsResult.Found)
        first as LyricsResult.Found
        assertFalse(first.cached)
        assertEquals("lrclib", first.doc.sourceId)
        assertEquals(SyncLevel.LINE, first.doc.sync)
        assertEquals(1, http.calls.size)

        val second = repo.load(queen)
        assertTrue(second is LyricsResult.Found)
        second as LyricsResult.Found
        assertTrue(second.cached)
        assertEquals(first.doc, second.doc)
        assertEquals(1, http.calls.size) // aucun nouvel appel réseau

        val cached = File(cacheDir(), TextMatch.trackKey(queen) + ".json")
        assertTrue(cached.isFile)
        assertTrue(!File(cacheDir(), cached.name + ".tmp").exists())
    }

    @Test
    fun fallsBackToLrcRedWhenLrclibFindsNothing() {
        val http = FakeHttp { url, _ ->
            when {
                url.startsWith("https://lrclib.net/api/get?") -> HttpResult(404, "")
                url.startsWith("https://lrclib.net/api/search?") -> HttpResult(200, "[]")
                url.startsWith("https://lrc.red/search.json?") -> HttpResult(200, lrcSearch)
                url == "https://lrc.red/s/GBUM71029606.json" -> HttpResult(200, lrcMeta)
                url == "https://lrc.red/s/GBUM71029606.lrc" -> HttpResult(200, lrcText)
                else -> HttpResult(404, "")
            }
        }
        val repo = LyricsRepository(cacheDir(), http, "1.0.0")
        val result = repo.load(queen)
        assertTrue(result is LyricsResult.Found)
        result as LyricsResult.Found
        assertEquals("lrcred", result.doc.sourceId)
        assertEquals("Lyrics from lrc.red", result.doc.credit)
        assertEquals("From lrc.red", result.doc.lines[0].text)
    }

    @Test
    fun networkErrorOnFirstProviderStillTriesSecond() {
        val http = FakeHttp { url, _ ->
            when {
                url.startsWith("https://lrclib.net/") -> HttpResult(503, "down")
                url.startsWith("https://lrc.red/search.json?") -> HttpResult(200, lrcSearch)
                url == "https://lrc.red/s/GBUM71029606.json" -> HttpResult(200, lrcMeta)
                url == "https://lrc.red/s/GBUM71029606.lrc" -> HttpResult(200, lrcText)
                else -> HttpResult(404, "")
            }
        }
        val result = LyricsRepository(cacheDir(), http, "1.0.0").load(queen)
        assertTrue(result is LyricsResult.Found)
        assertEquals("lrcred", (result as LyricsResult.Found).doc.sourceId)
    }

    @Test
    fun noMatchAnywhereGivesNotFound() {
        val http = FakeHttp { url, _ ->
            when {
                url.startsWith("https://lrclib.net/api/get?") -> HttpResult(404, "")
                url.startsWith("https://lrclib.net/api/search?") -> HttpResult(200, "[]")
                url.startsWith("https://lrc.red/search.json?") -> HttpResult(200, """{"hits":[]}""")
                else -> HttpResult(404, "")
            }
        }
        assertEquals(LyricsResult.NotFound, LyricsRepository(cacheDir(), http, "1.0.0").load(queen))
    }

    @Test
    fun failuresEverywhereGiveFailed() {
        val http = FakeHttp { _, _ -> HttpResult(503, "down") }
        val result = LyricsRepository(cacheDir(), http, "1.0.0").load(queen)
        assertTrue(result is LyricsResult.Failed)
        result as LyricsResult.Failed
        assertTrue(result.message.isNotBlank())
    }

    @Test
    fun lrcRedFailureAfterLrclibMissGivesFailed() {
        val http = FakeHttp { url, _ ->
            when {
                url.startsWith("https://lrclib.net/") -> HttpResult(404, "")
                else -> HttpResult(500, "down")
            }
        }
        val result = LyricsRepository(cacheDir(), http, "1.0.0").load(queen)
        assertTrue(result is LyricsResult.Failed)
    }

    @Test
    fun corruptCacheIsIgnoredAndReplaced() {
        val dir = cacheDir().apply { mkdirs() }
        val cached = File(dir, TextMatch.trackKey(queen) + ".json")
        cached.writeText("{not valid json")
        val http = FakeHttp { url, _ ->
            if (url.startsWith("https://lrclib.net/api/get?")) HttpResult(200, lrclibJson) else HttpResult(404, "")
        }
        val result = LyricsRepository(cacheDir(), http, "1.0.0").load(queen)
        assertTrue(result is LyricsResult.Found)
        assertFalse((result as LyricsResult.Found).cached)
        assertEquals(1, http.calls.size)
        // Le cache a été réécrit proprement.
        val again = LyricsRepository(cacheDir(), FakeHttp { _, _ -> HttpResult(500, "") }, "1.0.0").load(queen)
        assertTrue(again is LyricsResult.Found && again.cached)
    }

    @Test
    fun clearCacheEmptiesDirectory() {
        val http = FakeHttp { url, _ ->
            if (url.startsWith("https://lrclib.net/api/get?")) HttpResult(200, lrclibJson) else HttpResult(404, "")
        }
        val repo = LyricsRepository(cacheDir(), http, "1.0.0")
        repo.load(queen)
        assertEquals(1, cacheDir().listFiles()!!.size)
        repo.clearCache()
        assertEquals(0, cacheDir().listFiles()!!.size)
    }
}
