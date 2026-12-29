package app.renard.ui.twitch

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import app.renard.chat.ChatPictures
import app.renard.chat.ReplayChat
import app.renard.data.ChatRepository
import app.renard.data.PlayTarget
import app.renard.data.StoredSession
import app.renard.data.WatchRepository
import app.renard.data.api.ApiException
import app.renard.data.api.TwitchVideo
import app.renard.player.Playback
import app.renard.player.Program
import app.renard.ui.ErrorText
import app.renard.ui.toErrorText
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch

data class BroadcastState(
    val video: TwitchVideo? = null,
    val pictures: ChatPictures = ChatPictures(),
    val problem: ErrorText? = null,
)

/** Loads the past broadcast [id] of a Twitch channel and starts it. */
class BroadcastViewModel(
    private val watch: WatchRepository,
    private val chats: ChatRepository,
    private val playback: Playback,
    private val session: StoredSession,
    private val id: String,
    /** The second a link asked for, until it was shown. */
    private var start: Long?,
) : ViewModel() {
    val target = PlayTarget.TwitchBroadcast(id)

    private val mutableState = MutableStateFlow(BroadcastState())
    val state: StateFlow<BroadcastState> = mutableState.asStateFlow()

    val chat = ReplayChat(
        viewModelScope,
        load = { offset, cursor -> chats.replay(session, target, offset, cursor) },
        position = { playback.positionOf(target) },
    )

    init {
        val playing = playback.now.value?.program as? Program.Broadcast
        if (playing?.id == id) {
            seekToStart()
            viewModelScope.launch { show(playing.video) }
        } else {
            load()
        }
    }

    /** The screen is shown (again): something else may play by now. */
    fun shown() {
        if (mutableState.value.video != null && playback.positionOf(target) == null) load()
    }

    fun load() {
        mutableState.value = BroadcastState()
        viewModelScope.launch {
            try {
                val broadcast = playback.loading {
                    watch.broadcast(session, id).also { playback.play(session, it) }
                }
                seekToStart()
                show(broadcast.video)
            } catch (error: ApiException) {
                mutableState.value = BroadcastState(problem = error.toErrorText())
            }
        }
    }

    private fun seekToStart() {
        start?.let { playback.seekTo(it.toDouble()) }
        start = null
    }

    private suspend fun show(video: TwitchVideo) {
        mutableState.value = BroadcastState(video)
        mutableState.value = BroadcastState(video, chats.pictures(session, video.channel))
    }
}
