package app.renard.ui.library

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import app.renard.data.Card
import app.renard.data.LibraryRepository
import app.renard.data.Page
import app.renard.data.StoredSession
import app.renard.data.api.ApiException
import app.renard.data.api.PlaylistPage
import app.renard.data.videos
import app.renard.ui.ErrorText
import app.renard.ui.common.Pager
import app.renard.ui.toErrorText
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

data class PlaylistState(
    val playlist: PlaylistPage? = null,
    /** Whether the user may change it. */
    val own: Boolean = false,
    /** Whether its videos resume; null until known. */
    val remember: Boolean? = null,
    val changing: Boolean = false,
    val deleted: Boolean = false,
    val problem: ErrorText? = null,
)

class PlaylistViewModel(
    private val library: LibraryRepository,
    private val session: StoredSession,
    private val id: String,
) : ViewModel() {
    private val mutableState = MutableStateFlow(PlaylistState())
    val state: StateFlow<PlaylistState> = mutableState.asStateFlow()

    val list = Pager(viewModelScope).apply {
        open { next ->
            val page = if (next == null) {
                val playlist = library.playlist(session, id)
                mutableState.update { it.copy(playlist = playlist) }
                playlist.videos()
            } else {
                library.moreOfPlaylist(session, id, next)
            }
            numbered(page, next ?: "")
        }
    }

    init {
        attempt {
            val remember = library.remembersPositions(session, id)
            val own = library.ownPlaylists(session).any { it.id == id }
            mutableState.update { it.copy(own = own, remember = remember) }
        }
    }

    // A playlist may hold a video twice.
    private fun numbered(page: Page, token: String) = page.copy(
        cards = page.cards.filterIsInstance<Card.Video>().mapIndexed { index, card -> card.copy(key = "$token:$index:${card.key}") },
    )

    fun setRemember(remember: Boolean) = attempt {
        library.setRemembersPositions(session, id, remember)
        mutableState.update { it.copy(remember = remember) }
    }

    fun rename(name: String) = attempt {
        library.renamePlaylist(session, id, name)
        mutableState.update { it.copy(playlist = it.playlist?.copy(name = name)) }
    }

    fun remove(video: Card) = attempt {
        // Stored playlists come whole, so the list has the server's order.
        val index = list.state.value.cards.indexOf(video)
        if (index < 0) return@attempt
        library.removeFromPlaylist(session, id, index)
        list.remove(video.key)
        mutableState.update { it.copy(playlist = it.playlist?.run { copy(videos = videos - 1) }) }
    }

    fun delete() = attempt {
        library.deletePlaylist(session, id)
        mutableState.update { it.copy(deleted = true) }
    }

    /** One change at a time: the next one builds on it. */
    private fun attempt(change: suspend () -> Unit) {
        if (mutableState.value.changing) return
        mutableState.update { it.copy(changing = true) }
        viewModelScope.launch {
            val problem = try {
                change()
                null
            } catch (error: ApiException) {
                error.toErrorText()
            }
            mutableState.update { it.copy(changing = false, problem = problem) }
        }
    }
}
