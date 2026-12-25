package app.renard.chat

import app.renard.data.api.ChatEvent
import app.renard.data.api.ChatMessage
import app.renard.data.api.RoomState

/** One entry of a chat; [key] is unique within it. */
sealed interface ChatLine {
    val key: Long

    data class Message(
        override val key: Long,
        val message: ChatMessage,
        /** Who is answered, if that message is still there. */
        val answers: String? = null,
        /** A moderator took it back. */
        val removed: Boolean = false,
    ) : ChatLine

    data class Notice(override val key: Long, val text: String) : ChatLine

    /** The moderators emptied the chat here. */
    data class Emptied(override val key: Long) : ChatLine
}

/** The newest lines of a chat, oldest first. */
data class ChatLog(
    val lines: List<ChatLine> = emptyList(),
    val room: RoomState = RoomState(),
    private val nextKey: Long = 0,
) {
    operator fun plus(event: ChatEvent): ChatLog = when (event) {
        is ChatEvent.Said -> plus(event.message)
        is ChatEvent.Notice -> add(ChatLine.Notice(nextKey, event.text))
        is ChatEvent.Cleared -> if (event.login == null) add(ChatLine.Emptied(nextKey)) else withoutUser(event.login)
        is ChatEvent.Removed -> copy(lines = lines.filterNot { it.isMessage(event.messageId) })
        is ChatEvent.Room -> copy(room = room.with(event.state))
        ChatEvent.Connected, ChatEvent.Disconnected -> this
    }

    operator fun plus(message: ChatMessage): ChatLog {
        val answered = lines.lastOrNull { it.isMessage(message.replyTo) } as? ChatLine.Message
        return add(ChatLine.Message(nextKey, message, answered?.message?.displayName))
    }

    private fun add(line: ChatLine) = copy(lines = lines.takeLast(MAX_LINES - 1) + line, nextKey = nextKey + 1)

    private fun withoutUser(login: String) = copy(
        lines = lines.map { line ->
            if (line is ChatLine.Message && line.message.login.equals(login, ignoreCase = true)) line.copy(removed = true) else line
        },
    )

    private companion object {
        const val MAX_LINES = 200
    }
}

private fun ChatLine.isMessage(id: String?) = !id.isNullOrEmpty() && (this as? ChatLine.Message)?.message?.id == id

/** The server reports only what changed. */
private fun RoomState.with(change: RoomState) = RoomState(
    slowSeconds = change.slowSeconds ?: slowSeconds,
    followersOnlyMinutes = change.followersOnlyMinutes ?: followersOnlyMinutes,
    emoteOnly = change.emoteOnly ?: emoteOnly,
    subsOnly = change.subsOnly ?: subsOnly,
)
