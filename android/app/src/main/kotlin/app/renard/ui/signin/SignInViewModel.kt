package app.renard.ui.signin

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import app.renard.R
import app.renard.data.AccountRepository
import app.renard.data.ServerAddress
import app.renard.data.api.ApiException
import app.renard.data.parseServerAddress
import app.renard.ui.ErrorText
import app.renard.ui.toErrorText
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch

/** What the sign-in form shows besides its fields. */
data class SignInState(val busy: Boolean = false, val error: ErrorText? = null)

class SignInViewModel(private val accounts: AccountRepository) : ViewModel() {
    private val mutableState = MutableStateFlow(SignInState())
    val state: StateFlow<SignInState> = mutableState.asStateFlow()

    /** Signs in; on success the stored session changes the screen. */
    fun signIn(address: String, username: String, password: String) {
        if (mutableState.value.busy) return
        val server = when (val parsed = parseServerAddress(address)) {
            is ServerAddress.Valid -> parsed.url
            ServerAddress.NotHttps -> return fail(ErrorText(R.string.error_https))
            ServerAddress.Invalid -> return fail(ErrorText(R.string.error_address))
        }
        if (username.isBlank() || password.isEmpty()) return fail(ErrorText(R.string.error_missing_fields))
        mutableState.value = SignInState(busy = true)
        viewModelScope.launch {
            try {
                accounts.signIn(server, username.trim(), password)
                mutableState.value = SignInState()
            } catch (error: ApiException) {
                fail(error.toErrorText())
            }
        }
    }

    private fun fail(error: ErrorText) {
        mutableState.value = SignInState(error = error)
    }
}
