package app.renard.ui.library

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import app.renard.data.Card
import app.renard.data.LibraryRepository
import app.renard.data.Page
import app.renard.data.StoredSession
import app.renard.data.api.ApiException
import app.renard.data.toCard
import app.renard.ui.ErrorText
import app.renard.ui.common.Pager
import app.renard.ui.toErrorText
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

data class LibraryState(
    /** Whether the server records what is watched; null until known. */
    val recording: Boolean? = null,
    val problem: ErrorText? = null,
)

/** The user's playlists and what they watched. */
class LibraryViewModel(private val library: LibraryRepository, private val session: StoredSession) : ViewModel() {
    private val mutableState = MutableStateFlow(LibraryState())
    val state: StateFlow<LibraryState> = mutableState.asStateFlow()

    val playlists = Pager(viewModelScope).apply {
        open { Page(library.ownPlaylists(session).map { it.toCard() }, next = null) }
    }
    val history = Pager(viewModelScope).apply { open { before -> library.history(session, before) } }

    /** The screen is shown (again): other screens change both lists. */
    fun refresh() {
        playlists.refresh()
        history.refresh()
        attempt { showRecording(library.recordsHistory(session)) }
    }

    fun create(name: String) = attempt {
        library.createPlaylist(session, name)
        playlists.refresh()
    }

    fun forget(video: Card) = attempt {
        library.forgetWatch(session, video.key)
        history.remove(video.key)
    }

    fun clearHistory() = attempt {
        library.clearHistory(session)
        history.open { before -> library.history(session, before) }
    }

    fun setRecording(on: Boolean) = attempt { showRecording(library.setRecordsHistory(session, on)) }

    private fun showRecording(on: Boolean) = mutableState.update { it.copy(recording = on) }

    private fun attempt(change: suspend () -> Unit) {
        viewModelScope.launch {
            val problem = try {
                change()
                null
            } catch (error: ApiException) {
                error.toErrorText()
            }
            mutableState.update { it.copy(problem = problem) }
        }
    }
}
