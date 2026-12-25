package app.renard.data

import app.renard.chat.ChatPictures
import app.renard.data.api.ApiException
import app.renard.data.api.ChatAssets
import app.renard.data.api.ChatEvent
import app.renard.data.api.ChatPage
import kotlinx.coroutines.flow.Flow

/** The chats of live streams and of finished ones. */
class ChatRepository(private val accounts: AccountRepository) {
    fun live(session: StoredSession, target: PlayTarget): Flow<ChatEvent> = accounts.chat(session, path(target))

    /** The messages from [offset] seconds on, or the page [cursor] names. */
    suspend fun replay(session: StoredSession, target: PlayTarget, offset: Long, cursor: String?): ChatPage {
        val path = if (target is PlayTarget.YouTube) "x/chat/youtube/replay/${target.id}" else path(target)
        return accounts.call(session) { chatPage(it, path, offset, cursor) }
    }

    /** What is there of the emotes of the Twitch channel [login]. */
    suspend fun pictures(session: StoredSession, login: String): ChatPictures = ChatPictures(
        proxy = orNull { accounts.call(session) { config(it) }.imageProxyUrl },
        emotes = orNull<ChatAssets> { accounts.call(session) { chatAssets(it, login) } }?.emotes.orEmpty(),
    )

    /** Writes [text] as the user's linked Twitch account. */
    suspend fun send(session: StoredSession, login: String, text: String) =
        accounts.call(session) { sendChat(it, login, text) }

    /** Without pictures the emotes' names are shown. */
    private inline fun <T> orNull(request: () -> T): T? = try {
        request()
    } catch (_: ApiException) {
        null
    }
}

private fun path(target: PlayTarget): String = when (target) {
    is PlayTarget.YouTube -> "x/chat/youtube/${target.id}"
    is PlayTarget.TwitchChannel -> "x/chat/twitch/${target.login}"
    is PlayTarget.TwitchBroadcast -> "x/chat/twitch/vod/${target.id}"
}
