package app.renard.ui.twitch

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import app.renard.chat.ChatPictures
import app.renard.chat.LiveChat
import app.renard.data.AccountRepository
import app.renard.data.ChatRepository
import app.renard.data.NewsRepository
import app.renard.data.PlayTarget
import app.renard.data.StoredSession
import app.renard.data.TwitchRepository
import app.renard.data.api.ApiException
import app.renard.data.api.FollowedChannel
import app.renard.data.api.TwitchStream
import app.renard.player.Playback
import app.renard.player.Program
import app.renard.ui.ErrorText
import app.renard.ui.chat.ChatSender
import app.renard.ui.common.Alerts
import app.renard.ui.common.Pager
import app.renard.ui.toErrorText
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

data class TwitchChannelState(
    /** Whether [stream] is known. */
    val loaded: Boolean = false,
    /** Null while the channel is not live. */
    val stream: TwitchStream? = null,
    /** The user's follow; null if there is none. */
    val follow: FollowedChannel? = null,
    /** Whether [follow] is known and not just changing. */
    val mayFollow: Boolean = false,
    val writing: Writing = Writing.OFF,
    val problem: ErrorText? = null,
) {
    enum class Writing {
        /** The server does not offer it, or it is not known yet. */
        OFF,
        NEEDS_LINK,
        ON,
    }
}

/** The Twitch channel [login]: its stream, chat and past broadcasts. */
class TwitchChannelViewModel(
    private val twitch: TwitchRepository,
    private val accounts: AccountRepository,
    chats: ChatRepository,
    news: NewsRepository,
    private val playback: Playback,
    private val session: StoredSession,
    private val login: String,
) : ViewModel() {
    val target = PlayTarget.TwitchChannel(login)

    private val mutableState = MutableStateFlow(TwitchChannelState())
    val state: StateFlow<TwitchChannelState> = mutableState.asStateFlow()

    private val mutablePictures = MutableStateFlow(ChatPictures())
    val pictures: StateFlow<ChatPictures> = mutablePictures.asStateFlow()

    val chat = LiveChat(viewModelScope) { chats.live(session, target) }
    val sender = ChatSender(viewModelScope) { chats.send(session, login, it) }
    val broadcasts = Pager(viewModelScope)
    val alerts = Alerts(viewModelScope, news, session)

    init {
        load()
        broadcasts.open { next -> twitch.broadcasts(session, login, next) }
        viewModelScope.launch { mutablePictures.value = chats.pictures(session, login) }
        viewModelScope.launch { findFollow() }
    }

    /** The screen is shown (again): something else may play by now. */
    fun shown() {
        if (mutableState.value.stream != null && playback.positionOf(target) == null) load()
        viewModelScope.launch { findWriting() }
    }

    fun load() {
        mutableState.update { it.copy(loaded = false, problem = null) }
        viewModelScope.launch {
            try {
                playback.loading {
                    val stream = twitch.stream(session, login)
                    mutableState.update { it.copy(loaded = true, stream = stream) }
                    if (stream != null) playback.play(session, Program.Live(stream))
                }
            } catch (error: ApiException) {
                mutableState.update { it.copy(problem = error.toErrorText()) }
            }
        }
    }

    fun toggleFollow() {
        val before = mutableState.value
        if (!before.mayFollow) return
        mutableState.update { it.copy(mayFollow = false, problem = null) }
        viewModelScope.launch {
            try {
                if (before.follow == null) twitch.follow(session, login) else twitch.unfollow(session, before.follow.id)
            } catch (error: ApiException) {
                mutableState.update { it.copy(problem = error.toErrorText()) }
            }
            findFollow()
        }
    }

    private suspend fun findFollow() {
        try {
            val follow = twitch.followed(session, login)
            mutableState.update { it.copy(follow = follow, mayFollow = true) }
            // Only a followed channel can be told about.
            if (follow == null) alerts.clear() else alerts.load("twitch", follow.id)
        } catch (_: ApiException) {
            // The button stays away; the stream reports the problem.
        }
    }

    private suspend fun findWriting() {
        val me = try {
            accounts.me(session)
        } catch (_: ApiException) {
            return // Reading the chat still works.
        }
        val writing = when {
            !me.server.features.twitchChatSend -> TwitchChannelState.Writing.OFF
            me.twitch.linkedLogin == null -> TwitchChannelState.Writing.NEEDS_LINK
            else -> TwitchChannelState.Writing.ON
        }
        mutableState.update { it.copy(writing = writing) }
    }
}
