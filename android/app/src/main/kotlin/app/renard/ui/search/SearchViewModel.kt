package app.renard.ui.search

import androidx.annotation.StringRes
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import app.renard.R
import app.renard.data.BrowseRepository
import app.renard.data.StoredSession
import app.renard.data.api.ApiException
import app.renard.ui.common.Pager
import kotlin.time.Duration.Companion.milliseconds
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

enum class SearchFilter(val id: String, @param:StringRes val label: Int) {
    ALL("all", R.string.filter_all),
    VIDEOS("videos", R.string.filter_videos),
    CHANNELS("channels", R.string.filter_channels),
    PLAYLISTS("playlists", R.string.filter_playlists),
}

data class SearchState(
    val query: String = "",
    val filter: SearchFilter = SearchFilter.ALL,
    val suggestions: List<String> = emptyList(),
    /** Whether results are shown, not suggestions. */
    val submitted: Boolean = false,
)

class SearchViewModel(
    private val browse: BrowseRepository,
    private val session: StoredSession,
    /** What a link asked to search for. */
    query: String?,
) : ViewModel() {
    private val mutableState = MutableStateFlow(SearchState())
    val state: StateFlow<SearchState> = mutableState.asStateFlow()
    val results = Pager(viewModelScope)

    private var suggesting: Job? = null

    init {
        if (query != null) search(query)
    }

    fun type(query: String) {
        suggesting?.cancel()
        results.close()
        mutableState.update { it.copy(query = query, submitted = false) }
        val text = query.trim()
        if (text.isEmpty() || text.length > MAX_SUGGESTION_QUERY) {
            mutableState.update { it.copy(suggestions = emptyList()) }
            return
        }
        suggesting = viewModelScope.launch {
            delay(TYPING_PAUSE)
            val found = try {
                browse.suggestions(session, text)
            } catch (_: ApiException) {
                // Only a convenience: searching itself reports problems.
                emptyList()
            }
            mutableState.update { it.copy(suggestions = found) }
        }
    }

    fun search(query: String = mutableState.value.query, filter: SearchFilter = mutableState.value.filter) {
        suggesting?.cancel()
        val text = query.trim()
        mutableState.update { it.copy(query = query, filter = filter, submitted = text.isNotEmpty()) }
        if (text.isNotEmpty()) results.open { next -> browse.search(session, text, filter.id, next) }
    }

    private companion object {
        val TYPING_PAUSE = 250.milliseconds
        const val MAX_SUGGESTION_QUERY = 100
    }
}
