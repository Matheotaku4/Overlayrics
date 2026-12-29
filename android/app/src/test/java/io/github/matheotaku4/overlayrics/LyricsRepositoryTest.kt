package io.github.matheotaku4.overlayrics

import io.github.matheotaku4.overlayrics.data.SourceSettings
import io.github.matheotaku4.overlayrics.lyrics.LrcParser
import io.github.matheotaku4.overlayrics.lyrics.LyricsDoc
import io.github.matheotaku4.overlayrics.lyrics.LyricsFormat
import io.github.matheotaku4.overlayrics.lyrics.LyricsRepository
import io.github.matheotaku4.overlayrics.lyrics.LyricsResult
import io.github.matheotaku4.overlayrics.lyrics.SyncLevel
import io.github.matheotaku4.overlayrics.lyrics.TextMatch
import io.github.matheotaku4.overlayrics.lyrics.providers.FetchRef
import io.github.matheotaku4.overlayrics.lyrics.providers.LyricsCandidate
import io.github.matheotaku4.overlayrics.media.TrackInfo
import io.github.matheotaku4.overlayrics.util.HttpResult
import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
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
    private val lrcWordText = "[00:01.00]<00:01.00>She <00:01.30>keeps <00:02.00>In <00:02.30>her\n"

    private val ttmlWord = """
        <?xml version="1.0" encoding="UTF-8"?>
        <tt xmlns="http://www.w3.org/ns/ttml"><body><div>
          <p begin="00:01.000" end="00:03.000"><span begin="00:01.000" end="00:01.500">Hello </span><span begin="00:01.500" end="00:03.000">world</span></p>
        </div></body></tt>
    """.trimIndent()

    private fun cacheDir(): File = File(tmp.root, "lyrics")
    private fun lrclibOnly() = SourceSettings(order = listOf("lrclib"))
    private fun lrclibAndLrcRed() = SourceSettings(order = listOf("lrclib", "lrcred"))

    private fun lrcRedHappy(url: String, text: String = lrcText): HttpResult = when {
        url.startsWith("https://lrc.red/search.json?") -> HttpResult(200, lrcSearch)
        url == "https://lrc.red/s/GBUM71029606.json" -> HttpResult(200, lrcMeta)
        url == "https://lrc.red/s/GBUM71029606.lrc" -> HttpResult(200, text)
        else -> HttpResult(404, "")
    }

    @Test
    fun firstLoadHitsNetworkThenCacheServes() {
        val http = FakeHttp { url, _ ->
            if (url.startsWith("https://lrclib.net/api/get?")) HttpResult(200, lrclibJson) else HttpResult(404, "")
        }
        val repo = LyricsRepository(cacheDir(), http, "1.0.0")
        val first = repo.load(queen, lrclibOnly())
        assertTrue(first is LyricsResult.Found)
        first as LyricsResult.Found
        assertFalse(first.cached)
        assertEquals("lrclib", first.doc.sourceId)
        assertEquals(SyncLevel.LINE, first.doc.sync)
        assertEquals(1, http.calls.size)

        val second = repo.load(queen, lrclibOnly())
        assertTrue(second is LyricsResult.Found)
        second as LyricsResult.Found
        assertTrue(second.cached)
        assertEquals(first.doc, second.doc)
        assertEquals(1, http.calls.size) // aucun nouvel appel réseau

        val cached = File(cacheDir(), TextMatch.trackKey(queen) + ".json")
        assertTrue(cached.isFile)
        assertFalse(File(cacheDir(), cached.name + ".tmp").exists())
    }

    @Test
    fun onlyEnabledSourcesAreQueried() {
        val http = FakeHttp { url, _ ->
            when {
                url.startsWith("https://lrclib.net/") -> HttpResult(404, "")
                else -> lrcRedHappy(url)
            }
        }
        val repo = LyricsRepository(cacheDir(), http, "1.0.0")
        val withoutLrclib = SourceSettings(order = listOf("lrclib", "lrcred")).setEnabled("lrclib", false)
        val result = repo.load(queen, withoutLrclib)
        assertTrue(result is LyricsResult.Found)
        assertEquals("lrcred", (result as LyricsResult.Found).doc.sourceId)
        assertTrue(http.calls.none { it.startsWith("https://lrclib.net/") })
    }

    @Test
    fun defaultSourcesIncludeAllFiveInOrder() {
        assertEquals(
            listOf("betterlyrics", "unison", "lrclib", "youlyplus", "lrcred"),
            SourceSettings().enabled(),
        )
        assertEquals(
            listOf("lrclib", "lrcred"),
            SourceSettings(order = listOf("lrclib", "inconnu", "lrclib", "lrcred", "lrcred")).enabled(),
        )
        val moved = SourceSettings().move("lrcred", -1)
        assertEquals("lrcred", moved.enabled()[3])
        assertEquals("youlyplus", moved.enabled()[4])
        assertEquals("youlyplus", moved.move("lrcred", 1).enabled()[3])
        assertEquals("lrcred", moved.move("lrcred", 1).enabled()[4])
    }

    @Test
    fun fallsBackToLrcRedWhenLrclibFindsNothing() {
        val http = FakeHttp { url, _ ->
            when {
                url.startsWith("https://lrclib.net/api/get?") -> HttpResult(404, "")
                url.startsWith("https://lrclib.net/api/search?") -> HttpResult(200, "[]")
                else -> lrcRedHappy(url)
            }
        }
        val repo = LyricsRepository(cacheDir(), http, "1.0.0")
        val result = repo.load(queen, lrclibAndLrcRed())
        assertTrue(result is LyricsResult.Found)
        result as LyricsResult.Found
        assertEquals("lrcred", result.doc.sourceId)
        assertEquals("Lyrics from lrc.red", result.doc.creditText(false))
        assertEquals("lrc.red", result.doc.credit!!.service)
        assertEquals("From lrc.red", result.doc.lines[0].text)
    }

    @Test
    fun prefersBetterSyncPrecisionOverSourceOrder() {
        val http = FakeHttp { url, _ ->
            when {
                url.startsWith("https://lrclib.net/api/get?") -> HttpResult(200, lrclibJson)
                else -> lrcRedHappy(url, lrcWordText)
            }
        }
        val result = LyricsRepository(cacheDir(), http, "1.0.0").load(queen, lrclibAndLrcRed())
        assertTrue(result is LyricsResult.Found)
        result as LyricsResult.Found
        assertEquals("lrcred", result.doc.sourceId)
        assertEquals(SyncLevel.WORD, result.doc.sync)
        assertEquals("She keeps In her", result.doc.lines[0].text)
    }

    @Test
    fun sourceOrderBreaksTiesAtEqualSyncAndScore() {
        val http = FakeHttp { url, _ ->
            when {
                url.startsWith("https://lrclib.net/api/") -> HttpResult(200, lrclibJson)
                else -> lrcRedHappy(url)
            }
        }
        val result = LyricsRepository(cacheDir(), http, "1.0.0").load(queen, lrclibAndLrcRed())
        assertTrue(result is LyricsResult.Found)
        assertEquals("lrclib", (result as LyricsResult.Found).doc.sourceId)
    }

    @Test
    fun networkErrorOnFirstProviderStillTriesSecond() {
        val http = FakeHttp { url, _ ->
            when {
                url.startsWith("https://lrclib.net/") -> HttpResult(503, "down")
                else -> lrcRedHappy(url)
            }
        }
        val result = LyricsRepository(cacheDir(), http, "1.0.0").load(queen, lrclibAndLrcRed())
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
        assertEquals(LyricsResult.NotFound, LyricsRepository(cacheDir(), http, "1.0.0").load(queen, lrclibAndLrcRed()))
    }

    @Test
    fun failuresEverywhereGiveFailed() {
        val http = FakeHttp { _, _ -> HttpResult(503, "down") }
        val result = LyricsRepository(cacheDir(), http, "1.0.0").load(queen, SourceSettings())
        assertTrue(result is LyricsResult.Failed)
        result as LyricsResult.Failed
        assertTrue(result.message.isNotBlank())
        assertTrue(result.message.contains("503") || result.message.contains("indisponible"))
    }

    @Test
    fun lrcRedFailureAfterLrclibMissGivesFailed() {
        val http = FakeHttp { url, _ ->
            when {
                url.startsWith("https://lrclib.net/") -> HttpResult(404, "")
                else -> HttpResult(500, "down")
            }
        }
        val result = LyricsRepository(cacheDir(), http, "1.0.0").load(queen, lrclibAndLrcRed())
        assertTrue(result is LyricsResult.Failed)
    }

    @Test
    fun invalidMatchIsIgnored() {
        val wrong = """{"id":1,"trackName":"Completely Different","artistName":"Other","albumName":"","duration":60.0,"instrumental":false,"syncedLyrics":"[00:01.00]Nope"}"""
        val http = FakeHttp { url, _ ->
            when {
                url.startsWith("https://lrclib.net/api/get?") -> HttpResult(200, wrong)
                url.startsWith("https://lrclib.net/api/search?") -> HttpResult(200, "[]")
                else -> HttpResult(404, "")
            }
        }
        assertEquals(LyricsResult.NotFound, LyricsRepository(cacheDir(), http, "1.0.0").load(queen, lrclibOnly()))
    }

    @Test
    fun corruptCacheIsIgnoredAndReplaced() {
        val dir = cacheDir().apply { mkdirs() }
        val cached = File(dir, TextMatch.trackKey(queen) + ".json")
        cached.writeText("{not valid json")
        val http = FakeHttp { url, _ ->
            if (url.startsWith("https://lrclib.net/api/get?")) HttpResult(200, lrclibJson) else HttpResult(404, "")
        }
        val result = LyricsRepository(cacheDir(), http, "1.0.0").load(queen, lrclibOnly())
        assertTrue(result is LyricsResult.Found)
        assertFalse((result as LyricsResult.Found).cached)
        assertEquals(1, http.calls.size)
        // Le cache a été réécrit proprement.
        val again = LyricsRepository(cacheDir(), FakeHttp { _, _ -> HttpResult(500, "") }, "1.0.0").load(queen, lrclibOnly())
        assertTrue(again is LyricsResult.Found && again.cached)
    }

    @Test
    fun clearCacheEmptiesDirectoryAndManualCache() {
        val http = FakeHttp { url, _ ->
            if (url.startsWith("https://lrclib.net/api/get?")) HttpResult(200, lrclibJson) else HttpResult(404, "")
        }
        val repo = LyricsRepository(cacheDir(), http, "1.0.0")
        repo.load(queen, lrclibOnly())
        val manualDoc = LrcParser.parse(lrcText)!!.copy(sourceId = "lrclib", sourceLabel = "LRCLIB")
        repo.saveManual(queen, manualDoc)
        assertEquals(1, cacheDir().listFiles()!!.count { it.isFile })
        assertEquals(2, repo.clearCache())
        assertEquals(0, cacheDir().listFiles()!!.size)
        assertNull(repo.loadManual(queen))
    }

    @Test
    fun manualChoiceIsSavedLoadedAndCleared() {
        val repo = LyricsRepository(cacheDir(), FakeHttp { _, _ -> HttpResult(500, "") }, "1.0.0")
        val doc = LyricsDoc(sync = SyncLevel.LINE, lines = emptyList(), instrumentalOnly = true, sourceId = "x", sourceLabel = "X")
        repo.saveManual(queen, doc)
        val loaded = repo.loadManual(queen)
        assertTrue(loaded is LyricsResult.Found)
        assertTrue((loaded as LyricsResult.Found).cached)
        assertEquals("x", loaded.doc.sourceId)
        assertTrue(File(cacheDir(), "manual").isDirectory)
        repo.clearManual(queen)
        assertNull(repo.loadManual(queen))
    }

    @Test
    fun importLrcAndTtmlFiles() {
        val repo = LyricsRepository(cacheDir(), FakeHttp { _, _ -> HttpResult(500, "") }, "1.0.0")
        val lrc = repo.importLyrics(queen, "[00:01.00]Hello\n[00:04.00]World\n", "song.lrc")
        assertTrue(lrc is LyricsResult.Found)
        lrc as LyricsResult.Found
        assertEquals("file", lrc.doc.sourceId)
        assertEquals("Fichier local", lrc.doc.sourceLabel)
        assertEquals(SyncLevel.LINE, lrc.doc.sync)
        assertEquals(2, lrc.doc.lines.size)
        assertEquals("Hello", lrc.doc.lines[0].text)
        val lrcManual = repo.loadManual(queen) as LyricsResult.Found
        assertEquals("Hello", lrcManual.doc.lines[0].text)

        val ttml = repo.importLyrics(queen, ttmlWord, "song.ttml")
        assertTrue(ttml is LyricsResult.Found)
        ttml as LyricsResult.Found
        assertEquals(LyricsFormat.TTML, ttml.doc.format)
        assertEquals(SyncLevel.WORD, ttml.doc.sync)
        assertEquals("Hello world", ttml.doc.lines[0].text)

        val bad = repo.importLyrics(queen, "   \n  ", "vide.lrc")
        assertTrue(bad is LyricsResult.Failed)
    }

    @Test
    fun searchMergesSortsAndReportsErrors() {
        val lrclibAnswer = """[
            {"id":1,"trackName":"Killer Queen","artistName":"Tribute Band","albumName":"","duration":181.0,"instrumental":false,"syncedLyrics":"[00:01.00]Meh"},
            {"id":2,"trackName":"Killer Queen","artistName":"Queen","albumName":"Sheer Heart Attack","duration":181.0,"instrumental":false,"syncedLyrics":"[00:01.00]Good"}
        ]"""
        val http = FakeHttp { url, _ ->
            when {
                url.startsWith("https://lrclib.net/api/search?") -> HttpResult(200, lrclibAnswer)
                url.startsWith("https://lrc.red/search.json?") -> HttpResult(500, "down")
                else -> HttpResult(404, "")
            }
        }
        val repo = LyricsRepository(cacheDir(), http, "1.0.0")
        val found = repo.search(queen, "Killer Queen", lrclibAndLrcRed())
        assertEquals(2, found.candidates.size)
        assertEquals("2", found.candidates[0].id)
        assertEquals("1", found.candidates[1].id)
        assertTrue(found.candidates[0].score > found.candidates[1].score)
        assertTrue(found.candidates[0].score > 0.9f)
        assertEquals(1, found.errors.size)
        assertTrue(found.errors[0].contains("lrc.red"))
    }

    @Test
    fun fetchCandidateStoresManualChoice() {
        val http = FakeHttp { url, _ ->
            when {
                url == "https://lrclib.net/api/get/2" -> HttpResult(200, lrclibJson)
                else -> HttpResult(404, "")
            }
        }
        val repo = LyricsRepository(cacheDir(), http, "1.0.0")
        val candidate = LyricsCandidate(
            source = "lrclib",
            sourceLabel = "LRCLIB",
            id = "2",
            title = "Killer Queen",
            artist = "Queen",
            durationMs = 181_000L,
            sync = SyncLevel.LINE,
            formatLabel = "LRC",
            fetch = FetchRef.Lrclib(id = 2L),
        )
        val result = repo.fetchCandidate(queen, candidate, lrclibOnly())
        assertTrue(result is LyricsResult.Found)
        result as LyricsResult.Found
        assertFalse(result.cached)
        assertEquals("lrclib", result.doc.sourceId)
        assertEquals("Line one", result.doc.lines[0].text)
        val stored = repo.loadManual(queen) as LyricsResult.Found
        assertEquals("Line one", stored.doc.lines[0].text)
    }

    @Test
    fun fetchCandidateErrorsGiveFailed() {
        val http = FakeHttp { _, _ -> HttpResult(404, "") }
        val repo = LyricsRepository(cacheDir(), http, "1.0.0")
        val candidate = LyricsCandidate(
            source = "lrclib",
            sourceLabel = "LRCLIB",
            id = "9",
            title = "Killer Queen",
            artist = "Queen",
            fetch = FetchRef.Lrclib(id = 9L),
        )
        val failed = repo.fetchCandidate(queen, candidate, lrclibOnly())
        assertTrue(failed is LyricsResult.Failed)
        assertFalse((failed as LyricsResult.Failed).message.isBlank())
        assertNull(repo.loadManual(queen))

        val unknown = candidate.copy(source = "inconnue")
        assertTrue(repo.fetchCandidate(queen, unknown, lrclibOnly()) is LyricsResult.Failed)
        val noRef = candidate.copy(fetch = null)
        assertTrue(repo.fetchCandidate(queen, noRef, lrclibOnly()) is LyricsResult.Failed)
    }

    @Test
    fun fetchCandidateStoresInstrumentalDoc() {
        // Un document instrumental seul est accepté et mémorisé (comme un choix).
        val http = FakeHttp { url, _ ->
            if (url == "https://lrclib.net/api/get/5") {
                HttpResult(
                    200,
                    """{"id":5,"trackName":"Killer Queen","artistName":"Queen","albumName":"","duration":181.0,"instrumental":true,"plainLyrics":null,"syncedLyrics":null}""",
                )
            } else {
                HttpResult(404, "")
            }
        }
        val repo = LyricsRepository(cacheDir(), http, "1.0.0")
        val candidate = LyricsCandidate(
            source = "lrclib",
            sourceLabel = "LRCLIB",
            id = "5",
            title = "Killer Queen",
            artist = "Queen",
            fetch = FetchRef.Lrclib(id = 5L),
        )
        val result = repo.fetchCandidate(queen, candidate, lrclibOnly())
        assertTrue(result is LyricsResult.Found)
        assertTrue((result as LyricsResult.Found).doc.instrumentalOnly)
        assertNotNull(repo.loadManual(queen))
    }
}
