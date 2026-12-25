package app.renard.data

import app.renard.data.api.Credentials
import app.renard.data.api.ProgressReport
import app.renard.data.api.RenardApi
import app.renard.data.cache.ProgressDao
import app.renard.data.cache.ProgressRow
import app.renard.download.Downloads
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.test.runTest
import mockwebserver3.MockResponse
import mockwebserver3.MockWebServer
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

private class MemoryProgress : ProgressDao {
    val rows = mutableMapOf<Pair<String, String>, ProgressRow>()

    override suspend fun put(row: ProgressRow) {
        rows[row.service to row.videoId] = row
    }

    override suspend fun oldest(limit: Int) = rows.values.sortedBy { it.watchedAt }.take(limit)

    override suspend fun delete(service: String, videoId: String, watchedAt: Long) {
        if (rows[service to videoId]?.watchedAt == watchedAt) rows -= service to videoId
    }

    override suspend fun clear() = rows.clear()
}

private object NoSessions : SessionStore {
    override val state = flowOf(SessionState.Loading)

    override suspend fun save(session: StoredSession) = Unit

    override suspend fun clear(id: String) = Unit
}

class WatchRepositoryTest {
    @get:Rule
    val folder = TemporaryFolder()

    @Test
    fun progressWaitsUntilTheServerTakesIt() = runTest {
        MockWebServer().use { server ->
            server.start()
            val unsent = MemoryProgress()
            val accounts = AccountRepository(RenardApi(), NoSessions, "Test phone") {}
            val watch = WatchRepository(accounts, unsent, Downloads(folder.root, accounts, backgroundScope, schedule = {}))
            val session = StoredSession("s1", Credentials(server.url("/"), "secret"))

            server.enqueue(MockResponse(code = 503, body = """{"message":"later"}"""))
            watch.record(session, ProgressReport.Entry("aaaaaaaaaaa", 5, null, 1))
            assertEquals(setOf("youtube" to "aaaaaaaaaaa"), unsent.rows.keys)

            server.enqueue(MockResponse(code = 204))
            watch.record(session, ProgressReport.Entry("bbbbbbbbbbb", 7, 60, 2))
            assertEquals(emptySet<Pair<String, String>>(), unsent.rows.keys)
            server.takeRequest()
            val sent = RenardApi.json.decodeFromString(ProgressReport.serializer(), server.takeRequest().body!!.utf8())
            assertEquals(listOf("aaaaaaaaaaa", "bbbbbbbbbbb"), sent.entries.map { it.videoId })

            server.enqueue(MockResponse(code = 400, body = """{"message":"no","code":"invalid_request"}"""))
            watch.record(session, ProgressReport.Entry("ccccccccccc", 7, 60, 3))
            assertEquals("a refused entry must not block the next", emptySet<Pair<String, String>>(), unsent.rows.keys)
        }
    }
}
