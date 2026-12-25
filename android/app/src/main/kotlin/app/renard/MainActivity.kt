package app.renard

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.Surface
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Modifier
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewmodel.compose.viewModel
import app.renard.data.AccountRepository
import app.renard.data.SessionState
import app.renard.ui.me.MeScreen
import app.renard.ui.me.MeViewModel
import app.renard.ui.signin.SignInScreen
import app.renard.ui.signin.SignInViewModel
import app.renard.ui.theme.RenardTheme

/** The app's only activity. */
class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        val accounts = (application as RenardApp).container.accounts
        setContent {
            RenardTheme {
                Surface(Modifier.fillMaxSize()) { Root(accounts) }
            }
        }
    }
}

@Composable
private fun Root(accounts: AccountRepository) {
    val state by accounts.state.collectAsStateWithLifecycle(SessionState.Loading)
    when (val current = state) {
        // Reading the stored session takes a few milliseconds.
        SessionState.Loading -> Unit
        is SessionState.SignedOut -> SignInScreen(viewModel { SignInViewModel(accounts) }, current.address)
        // One view model per sign-in: another account starts empty.
        is SessionState.SignedIn ->
            MeScreen(viewModel(key = current.session.id) { MeViewModel(accounts, current.session) })
    }
}
