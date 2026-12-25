package app.renard

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.Surface
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.ui.Modifier
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewmodel.compose.viewModel
import app.renard.data.SessionState
import app.renard.ui.SignedInApp
import app.renard.ui.signin.SignInScreen
import app.renard.ui.signin.SignInViewModel
import app.renard.ui.theme.RenardTheme

/** The app's only activity. */
class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        val container = (application as RenardApp).container
        setContent {
            val prefs by container.settings.prefs.collectAsStateWithLifecycle()
            // Read within milliseconds, like the session.
            RenardTheme(prefs?.theme ?: return@setContent) {
                Surface(Modifier.fillMaxSize()) { Root(container) }
            }
        }
    }
}

@Composable
private fun Root(container: AppContainer) {
    val accounts = container.accounts
    val state by accounts.state.collectAsStateWithLifecycle(SessionState.Loading)
    when (val current = state) {
        // Reading the stored session takes a few milliseconds.
        SessionState.Loading -> Unit
        is SessionState.SignedOut -> SignInScreen(viewModel { SignInViewModel(accounts) }, current.address)
        // Another sign-in starts with fresh screens.
        is SessionState.SignedIn -> key(current.session.id) { SignedInApp(container, current.session) }
    }
}
