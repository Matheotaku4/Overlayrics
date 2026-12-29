package io.github.matheotaku4.overlayrics

import io.github.matheotaku4.overlayrics.lyrics.LyricsFormat
import io.github.matheotaku4.overlayrics.lyrics.ProviderException
import io.github.matheotaku4.overlayrics.lyrics.SyncLevel
import io.github.matheotaku4.overlayrics.lyrics.providers.BetterLyricsProvider
import io.github.matheotaku4.overlayrics.lyrics.providers.FetchRef
import io.github.matheotaku4.overlayrics.lyrics.providers.LrclibProvider
import io.github.matheotaku4.overlayrics.lyrics.providers.LrcredProvider
import io.github.matheotaku4.overlayrics.lyrics.providers.LyricsPlusProvider
import io.github.matheotaku4.overlayrics.lyrics.providers.UnisonProvider
import io.github.matheotaku4.overlayrics.media.TrackInfo
import io.github.matheotaku4.overlayrics.util.HttpFetcher
import io.github.matheotaku4.overlayrics.util.HttpResult
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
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

private val TTML_WORD = """
    <?xml version="1.0" encoding="UTF-8"?>
    <tt xmlns="http://www.w3.org/ns/ttml" xmlns:ttm="http://www.w3.org/ns/ttml#metadata" xml:lang="en">
      <body><div>
        <p begin="00:01.000" end="00:03.000"><span begin="00:01.000" end="00:01.500">Hello </span><span begin="00:01.500" end="00:03.000">world</span></p>
      </div></body>
    </tt>
""".trimIndent()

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
        val fetched = LrclibProvider(http).auto(queen)
        assertNotNull(fetched)
        fetched!!
        val doc = fetched.doc
        assertEquals(SyncLevel.LINE, doc.sync)
        assertEquals(LyricsFormat.LRC, doc.format)
        assertEquals("lrclib", doc.sourceId)
        assertEquals("LRCLIB", doc.sourceLabel)
        assertNull(doc.credit)
        assertEquals("She keeps", doc.lines[0].text)
        assertEquals(2_000L, doc.lines[0].startMs)
        assertEquals(5_000L, doc.lines[0].endMs)
        assertEquals(181_000L, doc.durationMs)
        assertEquals("Killer Queen", doc.title)
        val candidate = fetched.candidate!!
        assertEquals("LRCLIB", candidate.sourceLabel)
        assertEquals("1", candidate.id)
        assertEquals("LRC", candidate.formatLabel)
        assertEquals("She keeps\nIn her", candidate.preview)
        assertEquals(FetchRef.Lrclib(id = 1L, track = "Killer Queen", artist = "Queen", album = "Sheer Heart Attack", durationSec = 181L), candidate.fetch)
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
        val fetched = LrclibProvider(http).auto(queen)!!
        val doc = fetched.doc
        assertEquals(SyncLevel.WORD, doc.sync)
        assertEquals(LyricsFormat.ENHANCED_LRC, doc.format)
        assertEquals(2, http.calls.size)
        assertTrue(http.calls[1].startsWith("https://lrclib.net/api/search?"))
        assertEquals("She keeps In her", doc.lines[0].text)
        assertEquals(4, doc.lines[0].words.size)
        assertEquals("3", fetched.candidate!!.id)
        assertEquals("LRC enrichi", fetched.candidate!!.formatLabel)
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
        val doc = LrclibProvider(http).auto(queen)!!.doc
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
        val doc = LrclibProvider(http).auto(TrackInfo("Killer Queen", "Queen", "", null))!!.doc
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
        val doc = LrclibProvider(http).auto(queen)!!.doc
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
        val doc = LrclibProvider(http).auto(queen)!!.doc
        assertEquals(SyncLevel.PLAIN, doc.sync)
        assertEquals(LyricsFormat.PLAIN, doc.format)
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

    @Test
    fun manualSearchReturnsCandidatesWithFetchRefs() {
        val http = FakeHttp { url, _ ->
            if (url.startsWith("https://lrclib.net/api/search?")) {
                HttpResult(
                    200,
                    """[
                        {"id":1,"trackName":"Killer Queen","artistName":"Queen","albumName":"Sheer Heart Attack","duration":181.0,"instrumental":false,"syncedLyrics":"[00:01.00]One\n[00:03.00]Two"},
                        {"id":2,"trackName":"Killer Queen","artistName":"Tribute Band","albumName":"","duration":181.0,"instrumental":false,"syncedLyrics":"[00:01.00]Other"}
                    ]""",
                )
            } else {
                HttpResult(404, "")
            }
        }
        val candidates = LrclibProvider(http).search("Killer Queen", queen)
        assertEquals(2, candidates.size)
        val first = candidates[0]
        assertEquals("1", first.id)
        assertEquals("LRCLIB", first.sourceLabel)
        assertEquals(SyncLevel.LINE, first.sync)
        assertEquals("LRC", first.formatLabel)
        assertEquals("One\nTwo", first.preview)
        assertEquals(FetchRef.Lrclib(id = 1L, track = "Killer Queen", artist = "Queen", album = "Sheer Heart Attack", durationSec = 181L), first.fetch)
        assertTrue(first.score > candidates[1].score)
        assertTrue(http.calls[0].contains("q=Killer+Queen"))
        // Sans texte de recherche, le titre et l'artiste du morceau servent de requête.
        val hintCalls = FakeHttp { _, _ -> HttpResult(200, "[]") }
        LrclibProvider(hintCalls).search("  ", queen)
        assertTrue(hintCalls.calls[0].contains("track_name=Killer+Queen"))
        assertTrue(hintCalls.calls[0].contains("artist_name=Queen"))
        assertTrue(LrclibProvider(http).search("Killer", null).isNotEmpty())
    }

    @Test
    fun fetchByIdAndSignature() {
        val http = FakeHttp { url, _ ->
            when {
                url == "https://lrclib.net/api/get/7" -> HttpResult(
                    200,
                    """{"id":7,"trackName":"Killer Queen","artistName":"Queen","albumName":"","duration":181.0,"instrumental":false,"syncedLyrics":"[00:01.00]By id"}""",
                )
                url.startsWith("https://lrclib.net/api/get?") -> HttpResult(
                    200,
                    """{"id":8,"trackName":"Killer Queen","artistName":"Queen","albumName":"","duration":181.0,"instrumental":false,"syncedLyrics":"[00:01.00]By signature"}""",
                )
                else -> HttpResult(404, "")
            }
        }
        val provider = LrclibProvider(http)
        val byId = provider.fetch(FetchRef.Lrclib(id = 7L))
        assertEquals("By id", byId.doc.lines[0].text)
        assertEquals("lrclib", byId.doc.sourceId)
        val bySignature = provider.fetch(FetchRef.Lrclib(track = "Killer Queen", artist = "Queen", durationSec = 181L))
        assertEquals("By signature", bySignature.doc.lines[0].text)
        assertTrue(http.calls[1].contains("track_name=Killer+Queen"))
        assertEquals(0.9f, bySignature.candidate!!.score, 0.0001f)
    }

    @Test
    fun fetchNotFoundThrowsProviderException() {
        val http = FakeHttp { _, _ -> HttpResult(404, "") }
        try {
            LrclibProvider(http).fetch(FetchRef.Lrclib(id = 99L))
            throw AssertionError("ProviderException attendue")
        } catch (e: ProviderException) {
            assertTrue(e.message!!.contains("introuvables"))
        }
    }
}

class LrcredProviderTest {
    private val queen = TrackInfo("Killer Queen (Remastered 2011)", "Queen", "Sheer Heart Attack", 181_000L)
    private val searchJson = """
        {"hits":[
            {"isrc":"BAD/ISRC","title":"Killer Queen","artist":"Queen","duration":181.0},
            {"isrc":"GBCEE0700009","title":"Killer Queen (Live)","artist":"Queen","duration":185.0},
            {"isrc":"GBUM71029606","title":"Killer Queen (Remastered 2011)","artist":"Queen","duration":181.024,"album":"Sheer Heart Attack","year":1974}
        ]}
    """.trimIndent()
    private val lrcText = "[00:02.27]<00:02.27>She <00:02.56>keeps <00:02.95>Moët <00:03.41>et <00:03.80>Chandon <00:05.04>\n" +
        "[00:05.18]<00:05.18>In <00:05.45>her <00:05.80>pretty <00:06.21>cabinet <00:07.16>\n"

    private fun lrcOnlyMeta(): String =
        """{"isrc":"GBUM71029606","title":"Killer Queen (Remastered 2011)","artist":"Queen","album":"Sheer Heart Attack","duration":181.024,"page":"https://lrc.red/s/GBUM71029606","files":{"lrc":"https://lrc.red/s/GBUM71029606.lrc"}}"""

    private fun ttmlOnlyMeta(): String =
        """{"isrc":"GBUM71029606","title":"Killer Queen (Remastered 2011)","artist":"Queen","album":"Sheer Heart Attack","duration":181.024,"page":"https://lrc.red/s/GBUM71029606","files":{"ttml":"https://lrc.red/s/GBUM71029606.ttml"}}"""

    private fun happyHttp() = FakeHttp { url, _ ->
        when {
            url.startsWith("https://lrc.red/search.json?") -> HttpResult(200, searchJson)
            url == "https://lrc.red/s/GBUM71029606.json" -> HttpResult(200, lrcOnlyMeta())
            url == "https://lrc.red/s/GBUM71029606.lrc" -> HttpResult(200, lrcText)
            else -> HttpResult(404, "")
        }
    }

    @Test
    fun searchThenMetaThenLrcBuildsCreditedWordSyncedDoc() {
        val http = happyHttp()
        val fetched = LrcredProvider(http, "1.0.0").auto(queen)
        assertNotNull(fetched)
        fetched!!
        val doc = fetched.doc
        assertEquals(SyncLevel.WORD, doc.sync)
        assertEquals(LyricsFormat.ENHANCED_LRC, doc.format)
        assertEquals("lrcred", doc.sourceId)
        assertEquals("lrc.red", doc.sourceLabel)
        assertNotNull(doc.credit)
        assertEquals("lrc.red", doc.credit!!.service)
        assertEquals("https://lrc.red/s/GBUM71029606", doc.credit!!.url)
        assertEquals("Lyrics from lrc.red", doc.creditText(showGeneric = false))
        assertEquals("Killer Queen (Remastered 2011)", doc.title)
        assertEquals("Queen", doc.artist)
        assertEquals("Sheer Heart Attack", doc.album)
        assertEquals(181_024L, doc.durationMs)
        assertEquals("She keeps Moët et Chandon", doc.lines[0].text)
        assertEquals("lrc.red", fetched.candidate!!.sourceLabel)
        assertEquals("LRC enrichi", fetched.candidate!!.formatLabel)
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
    fun prefersTtmlWordSyncWhenAvailable() {
        val http = FakeHttp { url, _ ->
            when {
                url.startsWith("https://lrc.red/search.json?") -> HttpResult(200, searchJson)
                url == "https://lrc.red/s/GBUM71029606.json" -> HttpResult(200, ttmlOnlyMeta())
                url == "https://lrc.red/s/GBUM71029606.ttml" -> HttpResult(200, TTML_WORD)
                else -> HttpResult(404, "")
            }
        }
        val fetched = LrcredProvider(http, "1.0.0").auto(queen)!!
        val doc = fetched.doc
        assertEquals(LyricsFormat.TTML, doc.format)
        assertEquals(SyncLevel.WORD, doc.sync)
        assertEquals("Hello world", doc.lines[0].text)
        assertEquals("TTML", fetched.candidate!!.formatLabel)
        assertTrue(http.calls.any { it == "https://lrc.red/s/GBUM71029606.ttml" })
    }

    @Test
    fun ttmlFailureFallsBackToLrc() {
        val http = FakeHttp { url, _ ->
            when {
                url.startsWith("https://lrc.red/search.json?") -> HttpResult(200, searchJson)
                url == "https://lrc.red/s/GBUM71029606.json" -> HttpResult(
                    200,
                    """{"title":"Killer Queen","artist":"Queen","files":{"ttml":"https://lrc.red/s/GBUM71029606.ttml","lrc":"https://lrc.red/s/GBUM71029606.lrc"}}""",
                )
                url == "https://lrc.red/s/GBUM71029606.ttml" -> HttpResult(404, "")
                url == "https://lrc.red/s/GBUM71029606.lrc" -> HttpResult(200, lrcText)
                else -> HttpResult(404, "")
            }
        }
        val doc = LrcredProvider(http, "1.0.0").auto(queen)!!.doc
        assertEquals(SyncLevel.WORD, doc.sync)
        assertEquals("She keeps Moët et Chandon", doc.lines[0].text)
        assertEquals(LyricsFormat.ENHANCED_LRC, doc.format)
    }

    @Test
    fun urlOutsideLrcRedIsRefused() {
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
        try {
            LrcredProvider(http, "1.0.0").auto(queen)
            throw AssertionError("ProviderException attendue")
        } catch (e: ProviderException) {
            assertTrue(e.message!!.contains("refusée"))
        }
        // L'hôte extérieur n'a jamais été contacté.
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
    fun missingTtmlFileWithoutLrcGivesNull() {
        val http = FakeHttp { url, _ ->
            when {
                url.startsWith("https://lrc.red/search.json?") -> HttpResult(200, searchJson)
                url == "https://lrc.red/s/GBUM71029606.json" -> HttpResult(200, ttmlOnlyMeta())
                else -> HttpResult(404, "")
            }
        }
        assertNull(LrcredProvider(http, "1.0.0").auto(queen))
        assertEquals(3, http.calls.size)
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
                url == "https://lrc.red/s/GBUM71029606.json" -> HttpResult(200, lrcOnlyMeta())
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
    fun metaWithoutAnyFileThrows() {
        val http = FakeHttp { url, _ ->
            when {
                url.startsWith("https://lrc.red/search.json?") -> HttpResult(200, searchJson)
                url == "https://lrc.red/s/GBUM71029606.json" -> HttpResult(200, """{"title":"Killer Queen","artist":"Queen","files":{}}""")
                else -> HttpResult(404, "")
            }
        }
        try {
            LrcredProvider(http, "1.0.0").auto(queen)
            throw AssertionError("ProviderException attendue")
        } catch (e: ProviderException) {
            assertTrue(e.message!!.contains("aucun fichier"))
        }
    }

    @Test
    fun manualSearchBuildsCandidates() {
        val http = FakeHttp { url, _ ->
            if (url.startsWith("https://lrc.red/search.json?")) HttpResult(200, searchJson) else HttpResult(404, "")
        }
        val candidates = LrcredProvider(http, "1.0.0").search("Killer Queen", queen)
        assertEquals(2, candidates.size)
        val first = candidates.first { it.id == "GBUM71029606" }
        assertEquals(SyncLevel.WORD, first.sync)
        assertEquals("TTML", first.formatLabel)
        assertEquals("ISRC GBUM71029606 · 1974", first.preview)
        assertEquals("Sheer Heart Attack", first.album)
        assertEquals(FetchRef.Lrcred("GBUM71029606"), first.fetch)
        assertTrue(first.score > 0f)
        assertTrue(LrcredProvider(http, "1.0.0").search("   ", queen).isEmpty())
    }

    @Test
    fun fetchByIsrcReturnsCreditedDoc() {
        val http = happyHttp()
        val fetched = LrcredProvider(http, "1.0.0").fetch(FetchRef.Lrcred("GBUM71029606"))
        assertEquals("lrcred", fetched.doc.sourceId)
        assertEquals("Lyrics from lrc.red", fetched.doc.creditText(false))
        assertEquals(2, http.calls.size)
        assertTrue(http.calls[0] == "https://lrc.red/s/GBUM71029606.json")
    }

    @Test
    fun invalidIsrcsAreRejected() {
        assertTrue(LrcredProvider.validIsrc("GBUM71029606"))
        assertFalse(LrcredProvider.validIsrc(""))
        assertFalse(LrcredProvider.validIsrc("GBUM/7102"))
        assertFalse(LrcredProvider.validIsrc("A".repeat(33)))
    }
}

class BetterLyricsProviderTest {
    private val queen = TrackInfo("Killer Queen (Remastered 2011)", "Queen", "Sheer Heart Attack", 181_000L)

    private fun response(): String =
        org.json.JSONObject().put("ttml", TTML_WORD).put("score", 0.87).toString()

    @Test
    fun autoSendsSignatureAndParsesTtml() {
        val http = FakeHttp { url, _ ->
            if (url.startsWith("https://api.betterlyrics.org/getLyrics?")) HttpResult(200, response()) else HttpResult(404, "")
        }
        val fetched = BetterLyricsProvider(http).auto(queen)!!
        val doc = fetched.doc
        assertEquals("betterlyrics", doc.sourceId)
        assertEquals("Better Lyrics API", doc.sourceLabel)
        assertEquals(LyricsFormat.TTML, doc.format)
        assertEquals(SyncLevel.WORD, doc.sync)
        assertEquals("Hello world", doc.lines[0].text)
        assertEquals(2, doc.lines[0].words.size)
        assertEquals("Killer Queen", doc.title)
        assertEquals("Queen", doc.artist)
        assertEquals("Sheer Heart Attack", doc.album)
        assertEquals(181_000L, doc.durationMs)
        assertNull(doc.credit)
        val candidate = fetched.candidate!!
        assertEquals("TTML", candidate.formatLabel)
        assertEquals(0.87f, candidate.score, 0.0001f)
        assertEquals("Hello world", candidate.preview)
        assertEquals(FetchRef.BetterLyrics("Killer Queen", "Queen", "Sheer Heart Attack", 181L), candidate.fetch)
        val call = http.calls[0]
        assertTrue(call.contains("s=Killer+Queen"))
        assertTrue(call.contains("a=Queen"))
        assertTrue(call.contains("al=Sheer+Heart+Attack"))
        assertTrue(call.contains("d=181"))
    }

    @Test
    fun apiKeyIsSentOnlyWhenConfigured() {
        val withKey = FakeHttp { _, _ -> HttpResult(200, response()) }
        BetterLyricsProvider(withKey, "secret-key").auto(queen)
        assertEquals("secret-key", withKey.headersSeen[0]["X-API-Key"])
        val withoutKey = FakeHttp { _, _ -> HttpResult(200, response()) }
        BetterLyricsProvider(withoutKey).auto(queen)
        assertNull(withoutKey.headersSeen[0]["X-API-Key"])
    }

    @Test
    fun unauthorizedGivesClearMessage() {
        val http = FakeHttp { _, _ -> HttpResult(401, """{"error":"api key required"}""") }
        try {
            BetterLyricsProvider(http).auto(queen)
            throw AssertionError("ProviderException attendue")
        } catch (e: ProviderException) {
            assertTrue(e.message!!.contains("clé API"))
        }
    }

    @Test
    fun missingTtmlGivesFormatError() {
        val http = FakeHttp { _, _ -> HttpResult(200, """{"score":0.5}""") }
        try {
            BetterLyricsProvider(http).auto(queen)
            throw AssertionError("ProviderException attendue")
        } catch (e: ProviderException) {
            assertTrue(e.message!!.contains("sans paroles"))
        }
    }

    @Test
    fun searchOnlyOffersCurrentTrackWhenQueryMatches() {
        val http = FakeHttp { _, _ -> HttpResult(500, "should not be called") }
        val provider = BetterLyricsProvider(http)
        val match = provider.search("killer queen", queen)
        assertEquals(1, match.size)
        assertEquals(SyncLevel.SYLLABLE, match[0].sync)
        assertEquals("TTML", match[0].formatLabel)
        assertEquals("(aperçu disponible à la sélection)", match[0].preview)
        assertEquals(FetchRef.BetterLyrics("Killer Queen", "Queen", "Sheer Heart Attack", 181L), match[0].fetch)
        assertTrue(provider.search("unrelated zzz", queen).isEmpty())
        assertTrue(provider.search("killer", null).isEmpty())
        assertTrue(http.calls.isEmpty())
    }

    @Test
    fun fetchUsesReference() {
        val http = FakeHttp { _, _ -> HttpResult(200, response()) }
        val fetched = BetterLyricsProvider(http).fetch(FetchRef.BetterLyrics("Killer Queen", "Queen", "", 0))
        assertEquals("Hello world", fetched.doc.lines[0].text)
        assertNull(fetched.candidate!!.durationMs)
        assertTrue(http.calls[0].contains("al=&"))
        assertTrue(http.calls[0].endsWith("d=0"))
    }

    @Test
    fun missingTitleSkipsNetwork() {
        val http = FakeHttp { _, _ -> HttpResult(500, "nope") }
        assertNull(BetterLyricsProvider(http).auto(TrackInfo("", "Queen", "", 181_000L)))
        assertTrue(http.calls.isEmpty())
    }
}

class UnisonProviderTest {
    private val explorer = TrackInfo("Explorer", "Justice, Connan Mockasin", "Hyperdrama", 249_000L)

    private fun envelopeData(): String = """
        {"success":true,"data":{"id":13529,"videoId":"Ugr4KKK_SqY","song":"Explorer","artist":"Justice, Connan Mockasin","album":"Hyperdrama","duration":249.0,"format":"lrc","syncType":"linesync","lyrics":"[00:01.00]First\n[00:05.00]Second\n","submitter":{"displayName":"boidu","keyId":"a80e8e35"}}}
    """.trimIndent()

    @Test
    fun autoBuildsDocWithAttribution() {
        val http = FakeHttp { url, _ ->
            if (url.startsWith("https://unison.betterlyrics.org/lyrics?")) HttpResult(200, envelopeData()) else HttpResult(404, "")
        }
        val fetched = UnisonProvider(http).auto(explorer)!!
        val doc = fetched.doc
        assertEquals("unison", doc.sourceId)
        assertEquals("Unison", doc.sourceLabel)
        assertEquals(SyncLevel.LINE, doc.sync)
        assertEquals(2, doc.lines.size)
        val credit = doc.credit!!
        assertEquals("Unison", credit.service)
        assertEquals("https://unison.betterlyrics.org/song/Ugr4KKK_SqY", credit.url)
        assertEquals("boidu", credit.submitter)
        assertEquals("https://unison.betterlyrics.org/curator/a80e8e35", credit.submitterUrl)
        assertEquals("Lyrics from Unison · submitted by boidu", credit.text())
        assertEquals("Lyrics from Unison · submitted by boidu", doc.creditText(false))
        assertEquals(249_000L, fetched.candidate!!.durationMs)
        assertEquals(0.9f, fetched.candidate!!.score, 0.0001f)
        assertEquals(FetchRef.Unison("Ugr4KKK_SqY", 13529L, "Explorer", "Justice, Connan Mockasin", "Hyperdrama", 249L), fetched.candidate!!.fetch)
        assertTrue(http.calls[0].contains("song=Explorer"))
        assertTrue(http.calls[0].contains("artist=Justice%2C+Connan+Mockasin"))
        assertTrue(http.calls[0].contains("album=Hyperdrama"))
        assertTrue(http.calls[0].contains("duration=249"))
    }

    @Test
    fun linesyncTtmlIsDowngradedToLine() {
        val body = org.json.JSONObject()
            .put("success", true)
            .put(
                "data",
                org.json.JSONObject()
                    .put("videoId", "vid")
                    .put("song", "Explorer")
                    .put("artist", "Justice")
                    .put("format", "ttml")
                    .put("syncType", "linesync")
                    .put("lyrics", TTML_WORD),
            ).toString()
        val http = FakeHttp { _, _ -> HttpResult(200, body) }
        val doc = UnisonProvider(http).auto(TrackInfo("Explorer", "Justice", "", 249_000L))!!.doc
        assertEquals(SyncLevel.LINE, doc.sync)
        assertTrue(doc.lines[0].words.all { it.parts.isEmpty() })
        assertEquals("Hello world", doc.lines[0].text)
    }

    @Test
    fun notFoundMeansNoMatch() {
        val body = """{"success":false,"code":"NOT_FOUND","error":"not found"}"""
        val http = FakeHttp { _, _ -> HttpResult(404, body) }
        assertNull(UnisonProvider(http).auto(explorer))
    }

    @Test
    fun rateLimitedThrows() {
        val body = """{"success":false,"code":"RATE_LIMITED","error":"slow"}"""
        val http = FakeHttp { _, _ -> HttpResult(429, body) }
        try {
            UnisonProvider(http).auto(explorer)
            throw AssertionError("ProviderException attendue")
        } catch (e: ProviderException) {
            assertTrue(e.message!!.contains("débit limité"))
        }
    }

    @Test
    fun serverErrorThrows() {
        val http = FakeHttp { _, _ -> HttpResult(503, "down") }
        try {
            UnisonProvider(http).auto(explorer)
            throw AssertionError("ProviderException attendue")
        } catch (e: ProviderException) {
            assertTrue(e.message!!.contains("503"))
        }
    }

    @Test
    fun searchReturnsCandidatesFromEnvelope() {
        val body = """
            {"success":true,"data":[
                {"id":13529,"videoId":"Ugr4KKK_SqY","song":"Explorer","artist":"Justice","album":"Hyperdrama","duration":249.0,"format":"ttml","syncType":"richsync","confidence":"high","matchScore":0.8,"submitter":{"displayName":"boidu"}}
            ]}
        """.trimIndent()
        val http = FakeHttp { url, _ ->
            if (url.startsWith("https://unison.betterlyrics.org/lyrics/search?")) HttpResult(200, body) else HttpResult(404, "")
        }
        val candidates = UnisonProvider(http).search("Explorer Justice", explorer)
        assertEquals(1, candidates.size)
        val c = candidates[0]
        assertEquals("Ugr4KKK_SqY", c.id)
        assertEquals(SyncLevel.SYLLABLE, c.sync)
        assertEquals("TTML", c.formatLabel)
        assertEquals("TTML · syllabe · confiance high · par boidu", c.preview)
        assertEquals(0.8f, c.score, 0.0001f)
        assertEquals("Explorer", c.title)
        assertEquals(249_000L, c.durationMs)
        assertTrue(http.calls[0].contains("q=Explorer+Justice"))
        assertTrue(http.calls[0].contains("limit=12"))
        assertTrue(UnisonProvider(http).search("  ", explorer).isEmpty())
    }

    @Test
    fun fetchByVideoIdAndNumericId() {
        val http = FakeHttp { url, _ ->
            when {
                url.startsWith("https://unison.betterlyrics.org/lyrics?") -> HttpResult(200, envelopeData())
                url == "https://unison.betterlyrics.org/lyrics/13529" -> HttpResult(200, envelopeData())
                else -> HttpResult(404, "")
            }
        }
        val provider = UnisonProvider(http)
        val byVideo = provider.fetch(FetchRef.Unison(videoId = "Ugr4KKK_SqY", song = "", artist = "", album = ""))
        assertEquals("Explorer", byVideo.doc.title.orEmpty())
        val byId = provider.fetch(FetchRef.Unison(numericId = 13529L, song = "", artist = "", album = ""))
        assertEquals("unison", byId.doc.sourceId)
        assertTrue(http.calls[0].contains("v=Ugr4KKK_SqY"))
        assertEquals("https://unison.betterlyrics.org/lyrics/13529", http.calls[1])
    }
}

class LyricsPlusProviderTest {
    private val creep = TrackInfo("Creep", "Radiohead", "Pablo Honey", 238_640L)

    private fun sampleWordJson(): String = """
        {
          "type": "Word",
          "metadata": {
            "source": "Apple",
            "title": "Creep",
            "artist": "Radiohead",
            "album": "Pablo Honey",
            "language": "en",
            "totalDuration": "238.64",
            "agents": { "v1": { "type": "person", "name": "Radiohead", "alias": "v1" } }
          },
          "lyrics": [
            {
              "time": 19764,
              "duration": 2136,
              "text": "When you were here before",
              "syllabus": [
                { "time": 19764, "duration": 341, "text": "When " },
                { "time": 20105, "duration": 221, "text": "you were " },
                { "time": 20326, "duration": 281, "text": "here " },
                { "time": 20607, "duration": 234, "text": "be" },
                { "time": 20841, "duration": 1059, "text": "fore" },
                { "time": 21000, "duration": 300, "text": "(ooh) ", "isBackground": true }
              ],
              "element": { "key": "L1", "singer": "v1", "songPartIndex": 0 }
            },
            {
              "time": 24594,
              "duration": 2304,
              "text": "Second line",
              "syllabus": [
                { "time": 24594, "duration": 1000, "text": "Second " },
                { "time": 25594, "duration": 1304, "text": "line" }
              ]
            }
          ]
        }
    """.trimIndent()

    @Test
    fun autoParsesWordLevelKpoeTimeline() {
        val http = FakeHttp { url, _ ->
            if (url.contains("/v2/lyrics/get")) HttpResult(200, sampleWordJson()) else HttpResult(404, "")
        }
        val fetched = LyricsPlusProvider(http).auto(creep)!!
        val doc = fetched.doc
        assertEquals("youlyplus", doc.sourceId)
        assertEquals("YouLyPlus", doc.sourceLabel)
        assertEquals(LyricsFormat.KPOE, doc.format)
        assertEquals(SyncLevel.WORD, doc.sync)
        assertEquals(2, doc.lines.size)
        assertEquals("Creep", doc.title)
        assertEquals("Radiohead", doc.artist)
        assertEquals("Pablo Honey", doc.album)
        assertEquals(238_640L, doc.durationMs)
        assertEquals("en", doc.language)
        assertEquals("YouLyPlus", doc.credit!!.service)
        assertEquals("https://github.com/ibratabian17/LyricsPlus", doc.credit!!.url)
        assertEquals("Lyrics from YouLyPlus", doc.creditText(false))
        val line = doc.lines[0]
        assertEquals(19_764L, line.startMs)
        assertEquals(21_900L, line.endMs)
        assertEquals("v1", line.agent)
        assertEquals("Radiohead", line.singer)
        assertEquals("When you were here before", line.text)
        assertEquals(5, line.words.size)
        assertEquals(listOf("When", "you", "were", "here", "before"), line.words.map { it.text })
        assertEquals(20_607L, line.words[4].startMs)
        assertEquals(21_900L, line.words[4].endMs)
        assertEquals(2, line.words[4].parts.size)
        assertEquals("be", line.words[4].parts[0].text)
        assertEquals(20_607L, line.words[4].parts[0].startMs)
        assertEquals(20_841L, line.words[4].parts[0].endMs)
        assertEquals("fore", line.words[4].parts[1].text)
        assertEquals(21_900L, line.words[4].parts[1].endMs)
        assertEquals(1, line.background.size)
        assertEquals("(ooh)", line.background[0].text)
        assertEquals(21_000L, line.background[0].startMs)
        assertEquals("When you were here before\nSecond line", fetched.candidate!!.preview)
        assertEquals("KPoe", fetched.candidate!!.formatLabel)
        assertEquals(0.9f, fetched.candidate!!.score, 0.0001f)
        assertEquals(FetchRef.YouLyPlus("Creep", "Radiohead", "Pablo Honey", 239L), fetched.candidate!!.fetch)
        assertTrue(http.calls[0].contains("/v2/lyrics/get"))
        assertTrue(http.calls[0].contains("title=Creep"))
        assertTrue(http.calls[0].contains("artist=Radiohead"))
        assertTrue(http.calls[0].contains("album=Pablo+Honey"))
        assertTrue(http.calls[0].contains("duration=239"))
    }

    @Test
    fun typeNoneMeansNotFound() {
        val http = FakeHttp { _, _ -> HttpResult(404, """{"type":"None"}""") }
        assertNull(LyricsPlusProvider(http).auto(creep))
        assertEquals(1, http.calls.size)
    }

    @Test
    fun fallsBackToNextMirrorOnServerError() {
        var calls = 0
        val http = FakeHttp { _, _ ->
            calls++
            if (calls == 1) HttpResult(500, "boom") else HttpResult(200, sampleWordJson())
        }
        val fetched = LyricsPlusProvider(http).auto(creep)
        assertNotNull(fetched)
        assertEquals(2, http.calls.size)
        assertEquals("Creep", fetched!!.doc.title)
    }

    @Test
    fun allMirrorsFailingThrowsProviderException() {
        val http = FakeHttp { _, _ -> HttpResult(503, "down") }
        try {
            LyricsPlusProvider(http).auto(creep)
            throw AssertionError("ProviderException attendue")
        } catch (e: ProviderException) {
            assertTrue(e.message!!.contains("YouLyPlus"))
        }
        assertEquals(LyricsPlusProvider.HOSTS.size, http.calls.size)
    }

    @Test
    fun searchReturnsKpoeCandidates() {
        val body = """{"results":[
            {"id":{"db":"1187"},"isrc":"USRC17607839","title":"Creep","artist":"Radiohead","album":"Pablo Honey","durationMs":238640},
            {"id":{"qq":"x"},"isrc":null,"title":"Creep","artist":"Tribute Band","album":null,"durationMs":238000}
        ]}"""
        val http = FakeHttp { url, _ ->
            if (url.contains("/v1/songlist/search")) HttpResult(200, body) else HttpResult(404, "")
        }
        val candidates = LyricsPlusProvider(http).search("Creep Radiohead", creep)
        assertEquals(2, candidates.size)
        val first = candidates[0]
        assertEquals("USRC17607839", first.id)
        assertEquals("KPoe", first.formatLabel)
        assertEquals(SyncLevel.WORD, first.sync)
        assertEquals("ISRC USRC17607839", first.preview)
        assertEquals(FetchRef.YouLyPlus("Creep", "Radiohead", "Pablo Honey", 239L), first.fetch)
        assertTrue(first.score > candidates[1].score)
        assertEquals("x", candidates[1].id)
        assertEquals("", candidates[1].preview)
        assertTrue(http.calls[0].contains("/v1/songlist/search?q=Creep+Radiohead"))
        assertTrue(LyricsPlusProvider(http).search(" ", creep).isEmpty())
    }

    @Test
    fun fetchByReferenceAndLineOnlyFallback() {
        val lineOnly = """{"type":"Line","metadata":{"title":"Creep","artist":"Radiohead"},"lyrics":[
            {"time":1000,"duration":0,"text":"First line"},
            {"time":5000,"duration":2000,"text":"Second line"}
        ]}"""
        val http = FakeHttp { _, _ -> HttpResult(200, lineOnly) }
        val fetched = LyricsPlusProvider(http).fetch(FetchRef.YouLyPlus("Creep", "Radiohead", "", 0))
        val doc = fetched.doc
        assertEquals(SyncLevel.LINE, doc.sync)
        assertEquals(2, doc.lines.size)
        // Durée nulle : la ligne dure jusqu'à la suivante.
        assertEquals(5_000L, doc.lines[0].endMs)
        assertEquals(7_000L, doc.lines[1].endMs)
        assertEquals(1, doc.lines[1].words.size)
    }
}
