package app.renard.ui.me

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import app.renard.data.AccountRepository
import app.renard.data.StoredSession
import app.renard.data.api.ApiException
import app.renard.data.api.Me
import app.renard.ui.ErrorText
import app.renard.ui.toErrorText
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch

sealed interface MeState {
    data object Loading : MeState

    data class Loaded(val me: Me) : MeState

    data class Failed(val error: ErrorText) : MeState
}

class MeViewModel(
    private val accounts: AccountRepository,
    private val session: StoredSession,
) : ViewModel() {
    private val mutableState = MutableStateFlow<MeState>(MeState.Loading)
    val state: StateFlow<MeState> = mutableState.asStateFlow()

    /** The server's address as shown to the user. */
    val server: String = session.credentials.server.host

    /** What is shown stays until the answer is there. */
    fun load() {
        if (mutableState.value !is MeState.Loaded) mutableState.value = MeState.Loading
        viewModelScope.launch {
            mutableState.value = try {
                MeState.Loaded(accounts.me(session))
            } catch (error: ApiException) {
                MeState.Failed(error.toErrorText())
            }
        }
    }

    fun signOut() {
        viewModelScope.launch { accounts.signOut(session) }
    }
}
