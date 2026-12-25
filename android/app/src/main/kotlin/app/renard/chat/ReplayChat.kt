package app.renard.chat

import app.renard.data.api.ApiException
import app.renard.data.api.ChatMessage
import app.renard.data.api.ChatPage
import kotlin.time.Duration.Companion.milliseconds
import kotlin.time.Duration.Companion.seconds
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.update

/**
 * The chat of a finished stream, which follows the video.
 *
 * [load] gives the messages from a second of the video on, or those after a
 * page's cursor. [position] is where the video is, in seconds; null while
 * something else plays.
 */
class ReplayChat(
    scope: CoroutineScope,
    private val load: suspend (offset: Long, cursor: String?) -> ChatPage,
    private val position: () -> Long?,
) : Chat(scope) {
    /** The video's position at the last look; null before the first. */
    private var last: Long? = null

    /** Loaded messages whose time has not come. */
    private var ahead = emptyList<ChatMessage>()

    /** The pages overlap. */
    private val seen = mutableSetOf<Triple<Long, String, String>>()
    private var anchor = 0L
    private var cursor: String? = null

    /** The second up to which messages are loaded. */
    private var loaded = -1L
    private var complete = false

    override suspend fun run() {
        while (true) {
            position()?.let { now ->
                if (jumped(now)) restart(now)
                last = now
                show(now)
                if (!complete && loaded < now + AHEAD) {
                    try {
                        fetch()
                    } catch (error: ApiException) {
                        if (error.isFinal()) return became(ChatState.Status.GONE)
                        became(ChatState.Status.WAITING)
                        delay(RETRY)
                    }
                }
            }
            delay(TICK)
        }
    }

    /** Small steps back and steps within what is loaded change nothing. */
    private fun jumped(now: Long): Boolean {
        val before = last ?: return true
        return now < before - JUMP || now > maxOf(before + JUMP, loaded)
    }

    private fun restart(now: Long) {
        mutableState.value = ChatState()
        ahead = emptyList()
        seen.clear()
        anchor = now
        cursor = null
        loaded = -1
        complete = false
    }

    private fun show(now: Long) {
        val (due, later) = ahead.partition { it.offsetSeconds <= now }
        if (due.isEmpty()) return
        ahead = later
        mutableState.update { it.copy(log = due.fold(it.log, ChatLog::plus)) }
    }

    private suspend fun fetch() {
        val page = load(anchor, cursor)
        val new = page.messages.filter { seen.add(Triple(it.offsetSeconds, it.login, it.text)) }
        ahead = (ahead + new).sortedBy { it.offsetSeconds }
        cursor = page.nextCursor
        complete = page.nextCursor == null
        loaded = maxOf(loaded, new.maxOfOrNull { it.offsetSeconds } ?: -1, quietUntil(page.nextCursor))
        became(ChatState.Status.READY)
    }

    /** Twitch's cursors tell the second they lead to, also over a silence. */
    private fun quietUntil(cursor: String?): Long =
        cursor?.takeIf { it.startsWith("o") }?.drop(1)?.toLongOrNull()?.minus(1) ?: -1

    private companion object {
        val TICK = 250.milliseconds
        val RETRY = 10.seconds

        /** Seconds; a longer step is a jump to another part of the video. */
        const val JUMP = 10L

        /** How many seconds ahead of the video messages are loaded. */
        const val AHEAD = 60L
    }
}
