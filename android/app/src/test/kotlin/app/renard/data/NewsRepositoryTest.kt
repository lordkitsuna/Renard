package app.renard.data

import androidx.datastore.preferences.core.PreferenceDataStoreFactory
import app.renard.data.api.Credentials
import app.renard.data.api.RenardApi
import app.renard.data.api.ToldChannels
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.runTest
import mockwebserver3.MockResponse
import mockwebserver3.MockWebServer
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

private object SignedOutSessions : SessionStore {
    override val state = flowOf(SessionState.Loading)

    override suspend fun save(session: StoredSession) = Unit

    override suspend fun clear(id: String) = Unit
}

class NewsRepositoryTest {
    @get:Rule
    val folder = TemporaryFolder()

    private val scheduled = mutableListOf<Boolean>()

    private fun TestScope.repository(): NewsRepository {
        val data = PreferenceDataStoreFactory.create(scope = backgroundScope) { folder.root.resolve("news.preferences_pb") }
        return NewsRepository(AccountRepository(RenardApi(), SignedOutSessions, "Test phone") {}, data, scheduled::add)
    }

    private fun MockWebServer.session() = StoredSession("s1", Credentials(url("/"), "secret"))

    private fun MockWebServer.since() = takeRequest().url.queryParameter("since")

    private fun answer(body: String) = MockResponse(body = body)

    @Test
    fun newsCountsAsToldOnceItIsShown() = runTest {
        MockWebServer().use { server ->
            server.start()
            val news = repository()
            repeat(3) { server.enqueue(answer("""{"items":[],"cursor":"c$it"}""")) }

            news.tell(server.session()) { }
            assertNull("nothing is known yet", server.since())
            assertEquals(
                "failed",
                runCatching { news.tell(server.session()) { error("failed") } }.exceptionOrNull()?.message,
            )
            assertEquals("c0", server.since())
            news.tell(server.session()) { }
            assertEquals("asked again", "c0", server.since())
        }
    }

    @Test
    fun theServerIsAskedOnlyWhileAChannelIsChosen() = runTest {
        MockWebServer().use { server ->
            server.start()
            val news = repository()
            val channel = ToldChannels.Channel("youtube", "UC1", uploads = true, live = false)
            server.enqueue(
                answer("""{"channels":[{"service":"youtube","channelId":"UC1","uploads":true,"live":false}]}"""),
            )
            assertEquals(channel, news.choose(server.session(), channel))
            server.enqueue(answer("""{"items":[],"cursor":"c0"}"""))
            news.tell(server.session()) { }

            server.enqueue(answer("""{"channels":[]}"""))
            assertEquals(channel.copy(uploads = false), news.channel(server.session(), "youtube", "UC1"))
            assertEquals(listOf(true, false), scheduled)

            repeat(3) { server.takeRequest() }
            server.enqueue(answer("""{"items":[],"cursor":"c1"}"""))
            news.tell(server.session()) { }
            assertNull("what happened in between is no news", server.since())
        }
    }
}
