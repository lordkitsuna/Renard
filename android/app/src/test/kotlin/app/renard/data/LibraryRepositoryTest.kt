package app.renard.data

import app.renard.data.api.Credentials
import app.renard.data.api.RenardApi
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.test.runTest
import mockwebserver3.Dispatcher
import mockwebserver3.MockResponse
import mockwebserver3.MockWebServer
import mockwebserver3.RecordedRequest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Test

private object SignedOut : SessionStore {
    override val state = flowOf(SessionState.Loading)

    override suspend fun save(session: StoredSession) = Unit

    override suspend fun clear(id: String) = Unit
}

class LibraryRepositoryTest {
    private fun videos(vararg ids: String) = ids.joinToString { """{"type":"stream","url":"/watch?v=$it","title":"$it"}""" }

    private val answers = mapOf(
        "/x/playlist-prefs" to """[{"playlistId":"PL1","rememberPositions":false}]""",
        "/playlists/PL1" to """{"name":"Mix","relatedStreams":[${videos("a", "b", "a")}],"nextpage":"p2"}""",
        "/nextpage/playlists/PL1?nextpage=p2" to """{"relatedStreams":[${videos("c")}],"nextpage":"p3"}""",
        "/nextpage/playlists/PL1?nextpage=p3" to """{"relatedStreams":[${videos("d")}],"nextpage":null}""",
    )

    @Test
    fun aQueueLoadsAsFarAsItIsPlayed() = runTest {
        MockWebServer().use { server ->
            server.dispatcher = object : Dispatcher() {
                override fun dispatch(request: RecordedRequest) =
                    answers[request.target]?.let { MockResponse(body = it) } ?: MockResponse(code = 404)
            }
            server.start()
            val library = LibraryRepository(AccountRepository(RenardApi(), SignedOut, "Test phone") {})
            val session = StoredSession("s1", Credentials(server.url("/"), "secret"))
            fun Queue.ids() = videos.map { it.youTubeId }

            val start = library.queue(session, "PL1", "a")
            assertEquals("each video once", listOf("a", "b"), start.ids())
            assertEquals("b", start.after("a"))
            assertFalse(start.remember)

            val further = library.extend(session, start, "b")
            assertEquals(listOf("a", "b", "c"), further.ids())

            val whole = library.extend(session, further, "d")
            assertEquals(listOf("a", "b", "c", "d"), whole.ids())
            assertNull("the last one", whole.after("d"))
            assertNull("not in it", whole.after("x"))
        }
    }
}
