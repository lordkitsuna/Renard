package app.renard.ui.channel

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import app.renard.data.BrowseRepository
import app.renard.data.Card
import app.renard.data.NewsRepository
import app.renard.data.StoredSession
import app.renard.data.api.ApiException
import app.renard.data.api.ChannelPage
import app.renard.data.videos
import app.renard.ui.ErrorText
import app.renard.ui.common.Alerts
import app.renard.ui.common.Pager
import app.renard.ui.toErrorText
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

data class ChannelState(
    /** Null until the first answer. */
    val channel: ChannelPage? = null,
    /** The chosen tab; null is the videos. */
    val tab: ChannelPage.Tab? = null,
    /** Null while unknown. */
    val subscribed: Boolean? = null,
    val changing: Boolean = false,
    val problem: ErrorText? = null,
)

class ChannelViewModel(
    private val browse: BrowseRepository,
    news: NewsRepository,
    private val session: StoredSession,
    private val id: String,
) : ViewModel() {
    private val mutableState = MutableStateFlow(ChannelState())
    val state: StateFlow<ChannelState> = mutableState.asStateFlow()
    val list = Pager(viewModelScope)
    val alerts = Alerts(viewModelScope, news, session)

    init {
        openTab(null)
        viewModelScope.launch {
            try {
                val subscribed = browse.isSubscribed(session, id)
                mutableState.update { it.copy(subscribed = subscribed) }
                showAlerts(subscribed)
            } catch (_: ApiException) {
                // The button stays away; the list reports the problem.
            }
        }
    }

    fun openTab(tab: ChannelPage.Tab?) {
        mutableState.update { it.copy(tab = tab) }
        list.open { next ->
            val page = when {
                tab != null -> browse.tab(session, tab.data, next)
                next != null -> browse.moreOfChannel(session, id, next)
                else -> {
                    val channel = browse.channel(session, id)
                    mutableState.update { it.copy(channel = channel) }
                    channel.videos()
                }
            }
            page.copy(cards = page.cards.map(::withoutOwner))
        }
    }

    /** Only a followed channel can be told about. */
    private fun showAlerts(subscribed: Boolean) = if (subscribed) alerts.load("youtube", id) else alerts.clear()

    /** The page's header names the channel already. */
    private fun withoutOwner(card: Card): Card =
        if (card is Card.Video && card.channel?.id == id) card.copy(channel = null) else card

    fun toggleSubscribed() {
        val wanted = !(mutableState.value.subscribed ?: return)
        if (mutableState.value.changing) return
        mutableState.update { it.copy(changing = true, problem = null) }
        viewModelScope.launch {
            try {
                browse.setSubscribed(session, id, wanted)
                mutableState.update { it.copy(subscribed = wanted, changing = false) }
                showAlerts(wanted)
            } catch (error: ApiException) {
                mutableState.update { it.copy(changing = false, problem = error.toErrorText()) }
            }
        }
    }
}
