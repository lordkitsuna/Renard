package app.renard.ui.twitch

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import app.renard.data.AccountRepository
import app.renard.data.StoredSession
import app.renard.data.TwitchRepository
import app.renard.data.api.ApiException
import app.renard.data.api.LinkStart
import app.renard.data.api.Me
import app.renard.ui.ErrorText
import app.renard.ui.toErrorText
import kotlin.time.Duration.Companion.seconds
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

data class TwitchAccountState(
    val me: Me? = null,
    val busy: Boolean = false,
    /** The code the user is asked to enter at Twitch. */
    val link: LinkStart? = null,
    /** Twitch refused the link, or the code was not entered in time. */
    val linkFailed: Boolean = false,
    val problem: ErrorText? = null,
)

/** The user's Twitch account at the server: for the chat, and without ads. */
class TwitchAccountViewModel(
    private val twitch: TwitchRepository,
    private val accounts: AccountRepository,
    private val session: StoredSession,
) : ViewModel() {
    private val mutableState = MutableStateFlow(TwitchAccountState())
    val state: StateFlow<TwitchAccountState> = mutableState.asStateFlow()
    private var waiting: Job? = null

    init {
        load()
    }

    fun load() = change {}

    fun startLink() = change {
        waiting?.cancel()
        mutableState.update { it.copy(link = null, linkFailed = false) }
        val link = twitch.startLink(session)
        mutableState.update { it.copy(link = link) }
        waiting = viewModelScope.launch { await(link) }
    }

    fun unlink() = change { twitch.unlink(session) }

    /** Sends [token] to the server and nowhere else; then calls [saved]. */
    fun saveToken(token: String, saved: () -> Unit) = change {
        twitch.saveToken(session, token)
        saved()
    }

    fun removeToken() = change { twitch.removeToken(session) }

    /** Runs [request] and shows the account as it is then. */
    private fun change(request: suspend () -> Unit) {
        if (mutableState.value.busy) return
        mutableState.update { it.copy(busy = true, problem = null) }
        viewModelScope.launch {
            try {
                request()
                val me = accounts.me(session)
                mutableState.update { it.copy(me = me, busy = false) }
            } catch (error: ApiException) {
                mutableState.update { it.copy(busy = false, problem = error.toErrorText()) }
            }
        }
    }

    /** Asks the server until the user has entered the code. */
    private suspend fun await(link: LinkStart) {
        var interval = link.interval
        while (true) {
            delay(maxOf(interval, 1).seconds)
            val answer = try {
                twitch.link(session, link.linkId)
            } catch (error: ApiException) {
                if (error !is ApiException.Refused) continue // Offline for a moment.
                break
            }
            when (answer?.status) {
                null, "pending" -> Unit
                "slow_down" -> interval = answer.interval
                "linked" -> {
                    mutableState.update { it.copy(link = null) }
                    return load()
                }
                else -> break
            }
        }
        mutableState.update { it.copy(link = null, linkFailed = true) }
    }
}
