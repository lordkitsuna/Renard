package app.renard.download

import app.renard.data.AccountRepository
import app.renard.data.SessionState
import app.renard.data.SessionStore
import app.renard.data.StoredSession
import app.renard.data.WatchRepository
import app.renard.data.api.ApiException
import app.renard.data.api.Credentials
import app.renard.data.api.DownloadFormats
import app.renard.data.api.ProgressReport
import app.renard.data.api.RenardApi
import app.renard.data.api.Watch
import app.renard.data.cache.ProgressDao
import app.renard.data.cache.ProgressRow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.runTest
import mockwebserver3.Dispatcher
import mockwebserver3.MockResponse
import mockwebserver3.MockWebServer
import mockwebserver3.RecordedRequest
import okio.Buffer
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

private const val ID = "aaaaaaaaaaa"

private object NoSessions : SessionStore {
    override val state = flowOf(SessionState.Loading)

    override suspend fun save(session: StoredSession) = Unit

    override suspend fun clear(id: String) = Unit
}

private object NoProgress : ProgressDao {
    override suspend fun put(row: ProgressRow) = Unit

    override suspend fun oldest(limit: Int) = emptyList<ProgressRow>()

    override suspend fun delete(service: String, videoId: String, watchedAt: Long) = Unit

    override suspend fun clear() = Unit
}

/** Serves two files with ranges, as the server does. */
private class Files : Dispatcher() {
    val picture = ByteArray(300_000) { it.toByte() }
    val sound = ByteArray(100_000) { (it * 7).toByte() }

    /** How much of the picture is sent before the connection breaks. */
    var breaksAfter: Int? = null
    var status = 206
    val ranges = mutableListOf<String?>()

    override fun dispatch(request: RecordedRequest): MockResponse {
        ranges += request.headers["Range"]
        if (status != 206) {
            val code = if (status == 401) "login_required" else "unavailable"
            return MockResponse(code = status, body = """{"message":"no","code":"$code"}""")
        }
        val file = if (request.url.encodedPath.endsWith("/video")) picture else sound
        val from = request.headers["Range"]!!.removePrefix("bytes=").removeSuffix("-").toInt()
        val rest = file.copyOfRange(from, file.size)
        val sent = breaksAfter?.let { rest.copyOf(minOf(it, rest.size)) } ?: rest
        return MockResponse.Builder()
            .code(206)
            .body(Buffer().write(sent))
            .setHeader("Content-Length", "${rest.size}")
            .setHeader("Content-Range", "bytes $from-${file.size - 1}/${file.size}")
            .apply { if (sent.size < rest.size) onResponseEnd(mockwebserver3.SocketEffect.ShutdownConnection) }
            .build()
    }
}

class DownloadsTest {
    @get:Rule
    val folder = TemporaryFolder()

    private val server = MockWebServer()
    private val files = Files()
    private val scheduled = mutableListOf<Downloads.Schedule>()
    private val accounts = AccountRepository(RenardApi(), NoSessions, "Test phone") {}
    private val session get() = StoredSession("s1", Credentials(server.url("/"), "secret"))

    private val video = Watch(
        id = ID, kind = "video", title = "A title", description = null, thumbnail = null,
        channel = Watch.Channel(null, "Someone", null, -1), duration = 60, views = 1, likes = 1, uploaded = 1,
        media = null, chapters = emptyList(), subtitles = emptyList(), position = 3, upNext = null,
        related = emptyList(), segments = null, chat = null,
    )
    private val choice = Choice(
        DownloadFormats.Format(137, "video/mp4", files.picture.size.toLong(), 1080, 30),
        DownloadFormats.Format(140, "audio/mp4", files.sound.size.toLong()),
    )

    @Before
    fun start() {
        server.dispatcher = files
        server.start()
    }

    @After
    fun stop() = server.close()

    private fun TestScope.downloads() = Downloads(folder.root, accounts, backgroundScope, scheduled::add)

    private suspend fun Downloads.only() = all.first { it != null }!!.single()

    @Test
    fun aBrokenDownloadGoesOnWhereItStopped() = runTest {
        val downloads = downloads()
        downloads.add(video, choice)
        assertEquals(listOf(Downloads.Schedule.NOW), scheduled)
        files.breaksAfter = 120_000
        assertFalse(downloads.work(session))
        assertNull(downloads.finished(ID))

        files.breaksAfter = null
        // Also after a restart of the app.
        val restarted = downloads()
        assertTrue(restarted.work(session))
        val local = restarted.files(restarted.finished(ID)!!)
        assertTrue(files.picture.contentEquals(local.picture!!.readBytes()))
        assertTrue(files.sound.contentEquals(local.sound.readBytes()))
        assertEquals("bytes=0-", files.ranges.first())
        assertTrue("${files.ranges}", files.ranges[1]!!.removePrefix("bytes=").removeSuffix("-").toInt() > 0)
    }

    @Test
    fun aRefusedDownloadFailsAndABusyServerIsAskedAgain() = runTest {
        val downloads = downloads()
        downloads.add(video, choice)
        files.status = 503
        assertFalse(downloads.work(session))
        assertEquals(Download.Status.WAITING, downloads.only().status)
        files.status = 429
        assertFalse(downloads.work(session))
        files.status = 404
        assertTrue(downloads.work(session))
        assertEquals(Download.Status.FAILED, downloads.only().status)
    }

    @Test
    fun aRevokedSessionDeletesTheDownloads() = runTest {
        lateinit var downloads: Downloads
        val accounts = AccountRepository(RenardApi(), NoSessions, "Test phone") { downloads.forgetAccount() }
        downloads = Downloads(folder.root, accounts, backgroundScope, scheduled::add)
        downloads.add(video, choice)
        files.status = 401
        downloads.work(session)
        assertEquals(emptyList<Download>(), downloads.all.value)
        assertEquals(emptyList<String>(), folder.root.list()!!.toList())
        assertEquals(Downloads.Schedule.NEVER, scheduled.last())
    }

    @Test
    fun attemptsInVainComeToAnEnd() = runTest {
        val downloads = downloads()
        downloads.add(video, choice)
        files.status = 503
        var attempts = 1
        while (!downloads.work(session)) attempts++
        assertEquals(6, attempts)
        assertEquals(Download.Status.FAILED, downloads.only().status)
    }

    @Test
    fun anotherFileIsNotAppended() = runTest {
        val downloads = downloads()
        downloads.add(video, choice.copy(picture = choice.picture!!.copy(size = 200_000)))
        assertTrue(downloads.work(session))
        assertEquals(Download.Status.FAILED, downloads.only().status)
    }

    @Test
    fun removingLeavesNothing() = runTest {
        val downloads = downloads()
        downloads.add(video, choice)
        downloads.work(session)
        downloads.remove(ID)
        assertEquals(emptyList<Download>(), downloads.all.value)
        assertEquals(emptyList<String>(), folder.root.list()!!.toList())
    }

    @Test
    fun aDownloadedVideoOpensWithoutTheServer() = runTest {
        val downloads = downloads()
        downloads.add(video, choice)
        downloads.work(session)
        val watch = WatchRepository(accounts, NoProgress, downloads)
        val session = session
        server.close()
        assertEquals(3L, watch.load(session, ID).video.position)
        watch.record(session, ProgressReport.Entry(ID, 42, 60, 1))
        val program = watch.load(session, ID)
        assertEquals(42L, program.video.position)
        assertEquals("A title", program.title)
        assertEquals(files.picture.size.toLong(), program.files!!.picture!!.length())
        try {
            watch.load(session, "bbbbbbbbbbb")
            fail("it is not here")
        } catch (_: ApiException.Unreachable) {
            // As expected.
        }
    }
}
