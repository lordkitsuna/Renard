package app.renard.ui.watch

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import app.renard.chat.Chat
import app.renard.chat.LiveChat
import app.renard.chat.ReplayChat
import app.renard.data.Card
import app.renard.data.ChatRepository
import app.renard.data.LibraryRepository
import app.renard.data.PlayTarget
import app.renard.data.Queue
import app.renard.data.StoredSession
import app.renard.data.WatchRepository
import app.renard.data.api.ApiException
import app.renard.data.api.Watch
import app.renard.data.toCard
import app.renard.download.Downloads
import app.renard.player.Playback
import app.renard.ui.ErrorText
import app.renard.ui.download.Downloader
import app.renard.ui.toErrorText
import kotlinx.coroutines.async
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch

data class WatchState(
    val video: Watch? = null,
    val related: List<Card> = emptyList(),
    val problem: ErrorText? = null,
)

/** Loads the video [id] and starts it. */
class WatchViewModel(
    private val watch: WatchRepository,
    private val library: LibraryRepository,
    private val chats: ChatRepository,
    downloads: Downloads,
    private val playback: Playback,
    private val session: StoredSession,
    private val id: String,
    /** The playlist the video was opened from. */
    private val list: String?,
    /** The second a link asked for, until it was shown. */
    private var start: Long?,
) : ViewModel() {
    private val mutableState = MutableStateFlow(WatchState())
    val state: StateFlow<WatchState> = mutableState.asStateFlow()

    val comments = Comments(viewModelScope) { page -> watch.comments(session, id, page) }
    val transcript = TranscriptLoader(viewModelScope) { language -> watch.transcript(session, id, language) }
    val saver = Saver(viewModelScope, library, session, id)
    val downloader = Downloader(viewModelScope, downloads, session, id)

    val target = PlayTarget.YouTube(id)

    /** Null if the video has none. */
    var chat: Chat? = null
        private set

    init {
        val playing = playback.now.value?.takeIf { list == null || it.queue?.list == list }?.video?.takeIf { it.id == id }
        if (playing != null) {
            show(playing)
            seekToStart()
        } else {
            load()
        }
    }

    /** The screen is shown (again): another video may have played since. */
    fun shown() {
        val video = mutableState.value.video ?: return
        if (video.media != null && playback.now.value?.program?.target != target) load()
    }

    fun load() {
        mutableState.value = WatchState()
        viewModelScope.launch {
            try {
                playback.loading {
                    coroutineScope {
                        val queue = async { queue() }
                        val program = watch.load(session, id)
                        show(program.video)
                        playback.play(session, program, queue.await())
                        seekToStart()
                    }
                }
            } catch (error: ApiException) {
                mutableState.value = WatchState(problem = error.toErrorText())
            }
        }
    }

    private fun seekToStart() {
        start?.let { playback.seekTo(it.toDouble()) }
        start = null
    }

    /** Without its playlist the video still plays. */
    private suspend fun queue(): Queue? = try {
        list?.let { library.queue(session, it, id) }
    } catch (_: ApiException) {
        null
    }

    private fun show(video: Watch) {
        chat = when (video.chat?.type) {
            "live" -> LiveChat(viewModelScope) { chats.live(session, target) }
            "replay" -> ReplayChat(
                viewModelScope,
                load = { offset, cursor -> chats.replay(session, target, offset, cursor) },
                position = { playback.positionOf(target) },
            )
            else -> null
        }
        mutableState.value = WatchState(video, video.related.mapNotNull { it.toCard() }.distinctBy { it.key })
    }
}
