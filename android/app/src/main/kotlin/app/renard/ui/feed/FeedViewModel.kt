package app.renard.ui.feed

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import app.renard.data.Card
import app.renard.data.FeedFilter
import app.renard.data.FeedRepository
import app.renard.data.StoredSession
import app.renard.data.api.ApiException
import app.renard.data.api.GroupEntry
import app.renard.data.api.Prefs
import app.renard.ui.ErrorText
import app.renard.ui.common.PagerState
import app.renard.ui.toErrorText
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.flatMapLatest
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

data class FeedState(
    val filter: FeedFilter = FeedFilter(),
    val groups: List<GroupEntry.Group> = emptyList(),
    /** Shown above the feed; empty while a filter is set. */
    val live: List<Card.Video> = emptyList(),
    val list: PagerState = PagerState(),
    val refreshing: Boolean = false,
    /** Why the last refresh failed; the list then shows the cache. */
    val problem: ErrorText? = null,
)

/** The state apart from the cached cards. */
private data class Progress(
    val filter: FeedFilter = FeedFilter(),
    val groups: List<GroupEntry.Group> = emptyList(),
    val live: List<Card.Video> = emptyList(),
    val refreshing: Boolean = false,
    val problem: ErrorText? = null,
    val loadingMore: Boolean = false,
    val moreProblem: ErrorText? = null,
    val complete: Boolean = false,
)

@OptIn(ExperimentalCoroutinesApi::class)
class FeedViewModel(
    private val feed: FeedRepository,
    private val session: StoredSession,
    prefs: StateFlow<Prefs?>,
) : ViewModel() {
    private val progress = MutableStateFlow(Progress(FeedFilter(hideWatched = prefs.value?.feedHideWatched == true)))
    private var job: Job? = null

    private val cached = progress.map { it.filter }.distinctUntilChanged()
        .flatMapLatest { filter -> feed.observe(filter).map { filter to it } }

    val state: StateFlow<FeedState> = combine(progress, cached) { now, (filter, cards) ->
        // Right after a change the cache still answers for the old filter.
        show(now, if (filter == now.filter) cards else emptyList())
    }.stateIn(viewModelScope, SharingStarted.WhileSubscribed(STOP_AFTER_MS), FeedState())

    init {
        refresh()
    }

    fun show(filter: FeedFilter) {
        if (filter == progress.value.filter) return
        progress.update { it.copy(filter = filter) }
        refresh()
    }

    fun refresh() {
        val filter = progress.value.filter
        job?.cancel()
        progress.update {
            it.copy(refreshing = true, problem = null, loadingMore = false, moreProblem = null, complete = false)
        }
        job = viewModelScope.launch {
            val problem = attempt {
                feed.refresh(session, filter)
                val live = feed.live(session)
                val groups = feed.groups(session)
                progress.update { it.copy(live = live, groups = groups) }
            }
            progress.update { it.copy(refreshing = false, problem = problem) }
        }
    }

    /** The list was scrolled to its end. */
    fun more() {
        if (progress.value.moreProblem == null) loadMore()
    }

    fun retryMore() = loadMore()

    private fun loadMore() {
        val now = progress.value
        if (now.refreshing || now.loadingMore || now.complete || now.problem != null) return
        progress.update { it.copy(loadingMore = true, moreProblem = null) }
        job = viewModelScope.launch {
            var added = true
            val problem = attempt { added = feed.more(session, now.filter) }
            progress.update { it.copy(loadingMore = false, moreProblem = problem, complete = !added) }
        }
    }

    private suspend fun attempt(work: suspend () -> Unit): ErrorText? = try {
        work()
        null
    } catch (error: ApiException) {
        error.toErrorText()
    }

    private fun show(now: Progress, cards: List<Card.Video>): FeedState {
        val live = if (now.filter == FeedFilter()) now.live else emptyList()
        val pinned = live.map { it.key }.toSet()
        val list = PagerState(
            cards = cards.filterNot { it.key in pinned },
            loading = now.loadingMore,
            error = now.moreProblem,
            complete = now.complete,
        )
        return FeedState(now.filter, now.groups, live, list, now.refreshing, now.problem)
    }

    private companion object {
        const val STOP_AFTER_MS = 5_000L
    }
}
