package app.renard.ui.common

import app.renard.data.Card
import app.renard.data.Page
import app.renard.data.api.ApiException
import app.renard.ui.ErrorText
import app.renard.ui.toErrorText
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

data class PagerState(
    val cards: List<Card> = emptyList(),
    val loading: Boolean = false,
    val error: ErrorText? = null,
    /** Whether the last page is loaded. */
    val complete: Boolean = false,
)

/** Loads a list page by page, one request at a time. */
class Pager(private val scope: CoroutineScope) {
    private val mutableState = MutableStateFlow(PagerState())
    val state: StateFlow<PagerState> = mutableState.asStateFlow()

    private var job: Job? = null
    private var refreshing: Job? = null
    private var next: String? = null
    private var load: (suspend (next: String?) -> Page)? = null

    /** Starts over with another list; [load] gets null for its first page. */
    fun open(load: suspend (next: String?) -> Page) {
        job?.cancel()
        refreshing?.cancel()
        this.load = load
        next = null
        mutableState.value = PagerState()
        fetch()
    }

    /** Shows nothing until the next [open]. */
    fun close() {
        job?.cancel()
        refreshing?.cancel()
        load = null
        mutableState.value = PagerState()
    }

    /** The list was scrolled to its end. After an error only [retry] loads. */
    fun more() {
        if (mutableState.value.error == null) fetch()
    }

    fun retry() = fetch()

    /** Asks for the first page again and puts what is new on top. */
    fun refresh() {
        val load = load ?: return
        val before = mutableState.value
        if (before.loading) return
        if (before.cards.isEmpty()) {
            mutableState.value = PagerState()
            next = null
            return fetch()
        }
        refreshing?.cancel()
        refreshing = scope.launch {
            val page = try {
                load(null)
            } catch (_: ApiException) {
                return@launch // The list stays as it was.
            }
            mutableState.update { state ->
                if (page.next == null) {
                    state.copy(cards = page.cards, complete = true)
                } else {
                    state.copy(cards = (page.cards + state.cards).distinctBy(Card::key))
                }
            }
        }
    }

    /** Takes a card out of the list. */
    fun remove(key: String) = mutableState.update { state -> state.copy(cards = state.cards.filter { it.key != key }) }

    private fun fetch() {
        val load = load ?: return
        val before = mutableState.value
        if (before.loading || before.complete) return
        mutableState.value = before.copy(loading = true, error = null)
        job = scope.launch {
            mutableState.value = try {
                val page = load(next)
                next = page.next
                val cards = (mutableState.value.cards + page.cards).distinctBy(Card::key)
                PagerState(cards, complete = page.next == null)
            } catch (error: ApiException) {
                mutableState.value.copy(loading = false, error = error.toErrorText())
            }
        }
    }
}
