package io.github.matheotaku4.overlayrics

import io.github.matheotaku4.overlayrics.lyrics.ProviderException
import io.github.matheotaku4.overlayrics.lyrics.SyncLevel
import io.github.matheotaku4.overlayrics.lyrics.providers.LrclibProvider
import io.github.matheotaku4.overlayrics.lyrics.providers.LrcredProvider
import io.github.matheotaku4.overlayrics.media.TrackInfo
import io.github.matheotaku4.overlayrics.util.HttpFetcher
import io.github.matheotaku4.overlayrics.util.HttpResult
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class FakeHttp(private val handler: (String, Map<String, String>) -> HttpResult) : HttpFetcher {
    val calls = mutableListOf<String>()
    val headersSeen = mutableListOf<Map<String, String>>()

    override fun get(url: String, headers: Map<String, String>): HttpResult {
        calls.add(url)
        headersSeen.add(headers)
        return handler(url, headers)
    }
}

class LrclibProviderTest {
    private val queen = TrackInfo("Killer Queen (Remastered 2011)", "Queen", "Sheer Heart Attack", 181_000L)

    @Test
    fun exactSignatureHitBuildsLineSyncedDoc() {
        val http = FakeHttp { url, _ ->
            if (url.startsWith("https://lrclib.net/api/get?")) {
                HttpResult(
                    200,
                    """{"id":1,"trackName":"Killer Queen","artistName":"Queen","albumName":"Sheer Heart Attack","duration":181.0,"instrumental":false,"plainLyrics":"plain","syncedLyrics":"[00:02.00]She keeps\n[00:05.00]In her\n"}""",
                )
            } else {
                HttpResult(404, "")
            }
        }
        val doc = LrclibProvider(http).auto(queen)
        assertNotNull(doc)
        doc!!
        assertEquals(SyncLevel.LINE, doc.sync)
        assertEquals("lrclib", doc.sourceId)
        assertEquals("LRCLIB", doc.sourceLabel)
        assertNull(doc.credit)
        assertEquals("She keeps", doc.lines[0].text)
        assertEquals(2_000L, doc.lines[0].startMs)
        assertEquals(5_000L, doc.lines[0].endMs)
        assertEquals(181_000L, doc.durationMs)
        assertEquals("Killer Queen", doc.title)
        assertEquals(1, http.calls.size)
        assertTrue(http.calls[0].contains("track_name=Killer+Queen"))
        assertTrue(http.calls[0].contains("artist_name=Queen"))
        assertTrue(http.calls[0].contains("album_name=Sheer+Heart+Attack"))
        assertTrue(http.calls[0].contains("duration=181"))
    }

    @Test
    fun searchFallbackPrefersValidWordSyncRecord() {
        val answer = """[
            {"id":1,"trackName":"Killer Queen","artistName":"A Tribute Band","albumName":"","duration":181.0,"instrumental":false,"plainLyrics":"nope","syncedLyrics":"[00:01.00]Wrong artist"},
            {"id":2,"trackName":"Killer Queen","artistName":"Queen","albumName":"Sheer Heart Attack","duration":181.0,"instrumental":false,"plainLyrics":"plain","syncedLyrics":"[00:02.00]She keeps\n[00:05.00]In her\n"},
            {"id":3,"trackName":"Killer Queen","artistName":"Queen","albumName":"Sheer Heart Attack","duration":181.0,"instrumental":false,"plainLyrics":"plain","syncedLyrics":"[00:02.00]<00:02.00>She <00:02.40>keeps <00:05.00>In <00:05.40>her\n"}
        ]"""
        val http = FakeHttp { url, _ ->
            when {
                url.startsWith("https://lrclib.net/api/get?") -> HttpResult(404, """{"error":"not found"}""")
                url.startsWith("https://lrclib.net/api/search?") -> HttpResult(200, answer)
                else -> HttpResult(500, "")
            }
        }
        val doc = LrclibProvider(http).auto(queen)!!
        assertEquals(SyncLevel.WORD, doc.sync)
        assertEquals(2, http.calls.size)
        assertTrue(http.calls[1].startsWith("https://lrclib.net/api/search?"))
        assertEquals("She keeps In her", doc.lines[0].text)
        assertEquals(4, doc.lines[0].words.size)
    }

    @Test
    fun wrongRecordFromSignatureFallsThroughToSearch() {
        val http = FakeHttp { url, _ ->
            when {
                url.startsWith("https://lrclib.net/api/get?") -> HttpResult(
                    200,
                    """{"id":9,"trackName":"Killer Queen","artistName":"Some Cover Band","albumName":"","duration":181.0,"instrumental":false,"plainLyrics":"x","syncedLyrics":"[00:01.00]Cover"}""",
                )
                url.startsWith("https://lrclib.net/api/search?") -> HttpResult(
                    200,
                    """[{"id":2,"trackName":"Killer Queen","artistName":"Queen","albumName":"","duration":181.0,"instrumental":false,"plainLyrics":null,"syncedLyrics":"[00:01.00]Good line"}]""",
                )
                else -> HttpResult(404, "")
            }
        }
        val doc = LrclibProvider(http).auto(queen)!!
        assertEquals("Good line", doc.lines[0].text)
        assertEquals(2, http.calls.size)
    }

    @Test
    fun withoutDurationOnlySearchIsCalled() {
        val http = FakeHttp { url, _ ->
            if (url.startsWith("https://lrclib.net/api/search?")) {
                HttpResult(
                    200,
                    """[{"id":2,"trackName":"Killer Queen","artistName":"Queen","albumName":"","duration":181.0,"instrumental":false,"plainLyrics":null,"syncedLyrics":"[00:01.00]Line"}]""",
                )
            } else {
                HttpResult(500, "")
            }
        }
        val doc = LrclibProvider(http).auto(TrackInfo("Killer Queen", "Queen", "", null))!!
        assertEquals("Line", doc.lines[0].text)
        assertEquals(1, http.calls.size)
        assertTrue(http.calls[0].startsWith("https://lrclib.net/api/search?"))
        assertTrue(!http.calls[0].contains("duration="))
    }

    @Test
    fun instrumentalRecordBecomesInstrumentalOnlyDoc() {
        val http = FakeHttp { url, _ ->
            if (url.startsWith("https://lrclib.net/api/get?")) {
                HttpResult(
                    200,
                    """{"id":5,"trackName":"Killer Queen","artistName":"Queen","albumName":"","duration":181.0,"instrumental":true,"plainLyrics":null,"syncedLyrics":null}""",
                )
            } else {
                HttpResult(404, "")
            }
        }
        val doc = LrclibProvider(http).auto(queen)!!
        assertTrue(doc.instrumentalOnly)
        assertTrue(doc.lines.isEmpty())
        assertEquals(SyncLevel.PLAIN, doc.sync)
        assertEquals(181_000L, doc.durationMs)
    }

    @Test
    fun plainOnlyRecordFallsBackToPlainText() {
        val http = FakeHttp { url, _ ->
            if (url.startsWith("https://lrclib.net/api/get?")) {
                HttpResult(
                    200,
                    """{"id":6,"trackName":"Killer Queen","artistName":"Queen","albumName":"","duration":181.0,"instrumental":false,"plainLyrics":"First line\nSecond line","syncedLyrics":null}""",
                )
            } else {
                HttpResult(404, "")
            }
        }
        val doc = LrclibProvider(http).auto(queen)!!
        assertEquals(SyncLevel.PLAIN, doc.sync)
        assertEquals(2, doc.lines.size)
        assertEquals("First line", doc.lines[0].text)
    }

    @Test(expected = ProviderException::class)
    fun rateLimitedSignatureThrowsProviderException() {
        val http = FakeHttp { _, _ -> HttpResult(429, "slow down") }
        LrclibProvider(http).auto(queen)
    }

    @Test
    fun serverErrorOnSignatureThrowsProviderException() {
        val http = FakeHttp { _, _ -> HttpResult(503, "down") }
        try {
            LrclibProvider(http).auto(queen)
            throw AssertionError("ProviderException attendue")
        } catch (e: ProviderException) {
            assertTrue(e.message!!.contains("503"))
        }
    }

    @Test
    fun emptySearchMeansNoMatch() {
        val http = FakeHttp { url, _ ->
            when {
                url.startsWith("https://lrclib.net/api/get?") -> HttpResult(400, "bad")
                url.startsWith("https://lrclib.net/api/search?") -> HttpResult(200, "[]")
                else -> HttpResult(404, "")
            }
        }
        assertNull(LrclibProvider(http).auto(queen))
        assertEquals(2, http.calls.size)
    }

    @Test
    fun missingTitleOrArtistSkipsNetwork() {
        val http = FakeHttp { _, _ -> HttpResult(500, "should not be called") }
        assertNull(LrclibProvider(http).auto(TrackInfo("", "Queen", "", 181_000L)))
        assertNull(LrclibProvider(http).auto(TrackInfo("Killer Queen", "   ", "", 181_000L)))
        assertTrue(http.calls.isEmpty())
    }
}

class LrcredProviderTest {
    private val queen = TrackInfo("Killer Queen (Remastered 2011)", "Queen", "Sheer Heart Attack", 181_000L)
    private val searchJson = """
        {"hits":[
            {"isrc":"BAD/ISRC","title":"Killer Queen","artist":"Queen","duration":181.0},
            {"isrc":"GBCEE0700009","title":"Killer Queen (Live)","artist":"Queen","duration":185.0},
            {"isrc":"GBUM71029606","title":"Killer Queen (Remastered 2011)","artist":"Queen","duration":181.024}
        ]}
    """.trimIndent()
    private val metaJson = """
        {"isrc":"GBUM71029606","title":"Killer Queen (Remastered 2011)","artist":"Queen","album":"Sheer Heart Attack",
         "duration":181.024,"page":"https://lrc.red/s/GBUM71029606",
         "files":{"lrc":"https://lrc.red/s/GBUM71029606.lrc","ttml":"https://lrc.red/s/GBUM71029606.ttml"}}
    """.trimIndent()
    private val lrcText = "[00:02.27]<00:02.27>She <00:02.56>keeps <00:02.95>Moët <00:03.41>et <00:03.80>Chandon <00:05.04>\n" +
        "[00:05.18]<00:05.18>In <00:05.45>her <00:05.80>pretty <00:06.21>cabinet <00:07.16>\n"

    private fun happyHttp() = FakeHttp { url, _ ->
        when {
            url.startsWith("https://lrc.red/search.json?") -> HttpResult(200, searchJson)
            url == "https://lrc.red/s/GBUM71029606.json" -> HttpResult(200, metaJson)
            url == "https://lrc.red/s/GBUM71029606.lrc" -> HttpResult(200, lrcText)
            else -> HttpResult(404, "")
        }
    }

    @Test
    fun searchThenMetaThenLrcBuildsCreditedWordSyncedDoc() {
        val http = happyHttp()
        val doc = LrcredProvider(http, "1.0.0").auto(queen)
        assertNotNull(doc)
        doc!!
        assertEquals(SyncLevel.WORD, doc.sync)
        assertEquals("lrcred", doc.sourceId)
        assertEquals("lrc.red", doc.sourceLabel)
        assertEquals("Lyrics from lrc.red", doc.credit)
        assertEquals("Lyrics from lrc.red", doc.creditText(showGeneric = false))
        assertEquals("Killer Queen (Remastered 2011)", doc.title)
        assertEquals("Queen", doc.artist)
        assertEquals("Sheer Heart Attack", doc.album)
        assertEquals(181_024L, doc.durationMs)
        assertEquals("She keeps Moët et Chandon", doc.lines[0].text)
        assertEquals(3, http.calls.size)
        assertTrue(http.calls[0] == "https://lrc.red/search.json?q=Killer+Queen+Queen")
        // En-tête d'identification exigé par lrc.red sur chaque requête.
        for (headers in http.headersSeen) {
            val id = headers["X-Client-ID"]
            assertNotNull(id)
            assertTrue(id!!.startsWith("Overlayrics/1.0.0 (Android; https://github.com/Matheotaku4/Overlayrics);"))
        }
    }

    @Test
    fun lrcUrlOutsideLrcRedIsRefused() {
        val http = FakeHttp { url, _ ->
            when {
                url.startsWith("https://lrc.red/search.json?") -> HttpResult(200, searchJson)
                url == "https://lrc.red/s/GBUM71029606.json" -> HttpResult(
                    200,
                    """{"title":"Killer Queen","artist":"Queen","files":{"lrc":"https://evil.example/x.lrc"}}""",
                )
                else -> HttpResult(200, lrcText)
            }
        }
        assertNull(LrcredProvider(http, "1.0.0").auto(queen))
        assertEquals(2, http.calls.size)
    }

    @Test
    fun noValidHitStopsAfterSearch() {
        val http = FakeHttp { _, _ ->
            HttpResult(200, """{"hits":[{"isrc":"GBCEE0700009","title":"Killer Queen (Live)","artist":"Other Artist","duration":185.0}]}""")
        }
        assertNull(LrcredProvider(http, "1.0.0").auto(queen))
        assertEquals(1, http.calls.size)
    }

    @Test
    fun emptyHitsGivesNull() {
        val http = FakeHttp { _, _ -> HttpResult(200, """{"hits":[]}""") }
        assertNull(LrcredProvider(http, "1.0.0").auto(queen))
    }

    @Test
    fun missingLrcFileGivesNull() {
        val http = FakeHttp { url, _ ->
            when {
                url.startsWith("https://lrc.red/search.json?") -> HttpResult(200, searchJson)
                url == "https://lrc.red/s/GBUM71029606.json" -> HttpResult(
                    200,
                    """{"title":"Killer Queen","artist":"Queen","files":{"ttml":"https://lrc.red/s/GBUM71029606.ttml"}}""",
                )
                else -> HttpResult(404, "")
            }
        }
        assertNull(LrcredProvider(http, "1.0.0").auto(queen))
    }

    @Test(expected = ProviderException::class)
    fun searchServerErrorThrows() {
        val http = FakeHttp { _, _ -> HttpResult(500, "down") }
        LrcredProvider(http, "1.0.0").auto(queen)
    }

    @Test(expected = ProviderException::class)
    fun metaRateLimitThrowsInsteadOfNotFound() {
        val http = FakeHttp { url, _ ->
            when {
                url.startsWith("https://lrc.red/search.json?") -> HttpResult(200, searchJson)
                else -> HttpResult(429, "slow down")
            }
        }
        LrcredProvider(http, "1.0.0").auto(queen)
    }

    @Test(expected = ProviderException::class)
    fun lrcServerErrorThrowsInsteadOfNotFound() {
        val http = FakeHttp { url, _ ->
            when {
                url.startsWith("https://lrc.red/search.json?") -> HttpResult(200, searchJson)
                url == "https://lrc.red/s/GBUM71029606.json" -> HttpResult(200, metaJson)
                else -> HttpResult(503, "down")
            }
        }
        LrcredProvider(http, "1.0.0").auto(queen)
    }

    @Test
    fun missingMetaGivesNull() {
        val http = FakeHttp { url, _ ->
            if (url.startsWith("https://lrc.red/search.json?")) HttpResult(200, searchJson) else HttpResult(404, "")
        }
        assertNull(LrcredProvider(http, "1.0.0").auto(queen))
    }

    @Test
    fun invalidIsrcsAreRejected() {
        assertTrue(LrcredProvider.validIsrc("GBUM71029606"))
        assertTrue(!LrcredProvider.validIsrc(""))
        assertTrue(!LrcredProvider.validIsrc("GBUM/7102"))
        assertTrue(!LrcredProvider.validIsrc("A".repeat(33)))
    }
}
