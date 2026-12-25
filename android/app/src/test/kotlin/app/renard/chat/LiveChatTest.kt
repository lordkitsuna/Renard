package app.renard.chat

import app.renard.data.api.ApiException
import app.renard.data.api.ChatEvent
import app.renard.data.api.Credentials
import app.renard.data.api.RenardApi
import java.io.IOException
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.flow.toList
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runTest
import mockwebserver3.MockResponse
import mockwebserver3.MockWebServer
import org.junit.Assert.assertEquals
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class LiveChatTest {
    @Test
    fun theStreamsEventsArriveInOrder() = runTest {
        MockWebServer().use { server ->
            server.start()
            val credentials = Credentials(server.url("/"), "secret")
            val body = "event: chat\ndata: \"connected\"\n\n: ping\n\nevent: chat\ndata: {\"new\":1}\n\n" +
                "event: chat\ndata: {\"notice\":{\"text\":\"Hi\"}}\n\n"
            server.enqueue(MockResponse(code = 200, body = body))
            val events = RenardApi().chat(credentials, "x/chat/twitch/fox").toList()
            assertEquals(listOf(ChatEvent.Connected, ChatEvent.Notice("Hi")), events)
            assertEquals("/x/chat/twitch/fox", server.takeRequest().url.encodedPath)

            server.enqueue(MockResponse(code = 400, body = """{"message":"no","code":"invalid_request"}"""))
            val error = runCatching { RenardApi().chat(credentials, "x/chat/twitch/fox").toList() }.exceptionOrNull()
            assertEquals("invalid_request", (error as ApiException.Refused).code)
        }
    }

    @Test
    fun aLostConnectionIsTriedAgain() = runTest {
        var opened = 0
        val chat = LiveChat(this) {
            opened++
            flow {
                emit(ChatEvent.Notice("$opened"))
                throw if (opened < 3) ApiException.Unreachable(IOException("gone")) else ApiException.Refused(404, "not_found", "no")
            }
        }
        chat.start()
        chat.start()
        advanceTimeBy(500)
        assertEquals(ChatState.Status.WAITING, chat.state.value.status)
        advanceTimeBy(60_000)
        assertEquals(ChatState.Status.GONE, chat.state.value.status)
        assertEquals(listOf("1", "2", "3"), chat.state.value.log.lines.map { (it as ChatLine.Notice).text })
    }
}
