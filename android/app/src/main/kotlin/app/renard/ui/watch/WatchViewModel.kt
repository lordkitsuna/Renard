package app.renard.ui.watch

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import app.renard.data.Card
import app.renard.data.StoredSession
import app.renard.data.WatchRepository
import app.renard.data.api.ApiException
import app.renard.data.api.Watch
import app.renard.data.toCard
import app.renard.player.Playback
import app.renard.ui.ErrorText
import app.renard.ui.toErrorText
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch

data class WatchState(
    val video: Watch? = null,
    val related: List<Card> = emptyList(),
    val problem: ErrorText? = null,
)

/** Loads a video and starts it. */
class WatchViewModel(
    private val watch: WatchRepository,
    private val playback: Playback,
    private val session: StoredSession,
    private val id: String,
) : ViewModel() {
    private val mutableState = MutableStateFlow(WatchState())
    val state: StateFlow<WatchState> = mutableState.asStateFlow()

    val comments = Comments(viewModelScope) { page -> watch.comments(session, id, page) }
    val transcript = TranscriptLoader(viewModelScope) { language -> watch.transcript(session, id, language) }

    init {
        val playing = playback.now.value?.video?.takeIf { it.id == id }
        if (playing != null) show(playing) else load()
    }

    /** The screen is shown (again): another video may have played since. */
    fun shown() {
        val video = mutableState.value.video ?: return
        if (video.media != null && playback.now.value?.video?.id != id) load()
    }

    fun load() {
        mutableState.value = WatchState()
        viewModelScope.launch {
            try {
                val video = watch.load(session, id)
                show(video)
                playback.play(session, video)
            } catch (error: ApiException) {
                mutableState.value = WatchState(problem = error.toErrorText())
            }
        }
    }

    private fun show(video: Watch) {
        mutableState.value = WatchState(video, video.related.mapNotNull { it.toCard() }.distinctBy { it.key })
    }
}
