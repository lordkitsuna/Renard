package app.renard.chat

import app.renard.data.api.ApiException
import app.renard.data.api.ChatMessage
import app.renard.data.api.ChatPage
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class ReplayChatTest {
    private var now: Long? = null
    private val asked = mutableListOf<String>()

    /** A message every 10 seconds, three to a page, for 500 seconds. */
    private fun page(offset: Long, cursor: String?): ChatPage {
        asked += cursor ?: "$offset"
        val from = cursor?.drop(1)?.toLong() ?: offset
        // Pages start a little early, so that they overlap.
        val times = (0L..500L step 10).filter { it >= from - 10 }.take(3)
        val next = (times.last() + 1).takeIf { it < 500 }
        return ChatPage(times.map { ChatMessage(login = "a", text = "$it", offsetSeconds = it) }, next?.let { "o$it" })
    }

    private fun Chat.texts() = state.value.log.lines.map { (it as ChatLine.Message).message.text }

    private fun TestScope.at(second: Long) {
        now = second
        advanceTimeBy(5_000)
    }

    @Test
    fun theChatFollowsTheVideo() = runTest {
        val chat = ReplayChat(this, ::page) { now }
        chat.start()
        advanceTimeBy(5_000)
        assertEquals("nothing plays yet", emptyList<String>(), asked)

        at(0)
        assertEquals(listOf("0"), chat.texts())
        val loaded = asked.size
        at(0)
        assertEquals("no more than a minute ahead", loaded, asked.size)
        at(12)
        at(21)
        assertEquals(listOf("0", "10", "20"), chat.texts())
        at(15)
        assertEquals("a small step back changes nothing", listOf("0", "10", "20"), chat.texts())

        at(300)
        assertEquals("a jump starts over there", listOf("290", "300"), chat.texts())
        at(100)
        assertEquals(listOf("90", "100"), chat.texts())
        at(495)
        assertEquals(listOf("490"), chat.texts().takeLast(1))
        val end = asked.size
        at(500)
        assertEquals("the end is loaded once", end, asked.size)
        chat.stop()
    }

    @Test
    fun aMissingReplayIsNotAskedForAgain() = runTest {
        var requests = 0
        val chat = ReplayChat(this, { _, _ ->
            requests++
            throw if (requests == 1) ApiException.Refused(502, "upstream", "no") else ApiException.Refused(404, "not_found", "no")
        }) { 0 }
        chat.start()
        advanceTimeBy(5_000)
        assertEquals(ChatState.Status.WAITING, chat.state.value.status)
        advanceTimeBy(60_000)
        assertEquals(ChatState.Status.GONE, chat.state.value.status)
        assertEquals(2, requests)
    }
}
