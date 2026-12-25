package app.renard

import android.content.Intent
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
import app.renard.data.PlayTarget
import app.renard.data.SessionState
import app.renard.data.playTarget
import app.renard.ui.SignedInApp
import app.renard.ui.signin.SignInScreen
import app.renard.ui.signin.SignInViewModel
import app.renard.ui.theme.RenardTheme
import kotlinx.coroutines.flow.MutableStateFlow

/** The app's only activity. */
class MainActivity : ComponentActivity() {
    /** What a notification wants shown, until it is. */
    private val asked = MutableStateFlow<PlayTarget?>(null)

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        if (savedInstanceState == null) ask(intent)
        val container = (application as RenardApp).container
        setContent {
            val prefs by container.settings.prefs.collectAsStateWithLifecycle()
            // Read within milliseconds, like the session.
            RenardTheme(prefs?.theme ?: return@setContent) {
                Surface(Modifier.fillMaxSize()) { Root(container, asked) }
            }
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        ask(intent)
    }

    private fun ask(intent: Intent) {
        // Reopening the app from the recent apps repeats its last intent.
        if (intent.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY != 0) return
        asked.value = intent.dataString?.let(::playTarget) ?: return
    }
}

@Composable
private fun Root(container: AppContainer, asked: MutableStateFlow<PlayTarget?>) {
    val accounts = container.accounts
    val state by accounts.state.collectAsStateWithLifecycle(SessionState.Loading)
    when (val current = state) {
        // Reading the stored session takes a few milliseconds.
        SessionState.Loading -> Unit
        is SessionState.SignedOut -> SignInScreen(viewModel { SignInViewModel(accounts) }, current.address)
        // Another sign-in starts with fresh screens.
        is SessionState.SignedIn -> key(current.session.id) { SignedInApp(container, current.session, asked) }
    }
}
