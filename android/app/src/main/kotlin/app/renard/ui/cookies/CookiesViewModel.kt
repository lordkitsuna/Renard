package app.renard.ui.cookies

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import app.renard.data.LibraryRepository
import app.renard.data.StoredSession
import app.renard.data.api.ApiException
import app.renard.data.api.CookieStatus
import app.renard.ui.ErrorText
import app.renard.ui.toErrorText
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

data class CookiesState(val status: CookieStatus? = null, val busy: Boolean = false, val problem: ErrorText? = null)

/** The YouTube cookies the server keeps for the user. */
class CookiesViewModel(private val library: LibraryRepository, private val session: StoredSession) : ViewModel() {
    private val mutableState = MutableStateFlow(CookiesState())
    val state: StateFlow<CookiesState> = mutableState.asStateFlow()

    init {
        load()
    }

    fun load() = run { library.cookies(session) }

    /** Sends [text] to the server and nowhere else; then calls [saved]. */
    fun save(text: String, saved: () -> Unit) = run { library.saveCookies(session, text).also { saved() } }

    fun test() = run { library.testCookies(session) }

    fun remove() = run { library.removeCookies(session) }

    private fun run(request: suspend () -> CookieStatus) {
        if (mutableState.value.busy) return
        mutableState.update { it.copy(busy = true, problem = null) }
        viewModelScope.launch {
            try {
                val status = request()
                mutableState.value = CookiesState(status)
            } catch (error: ApiException) {
                mutableState.update { it.copy(busy = false, problem = error.toErrorText()) }
            }
        }
    }
}
