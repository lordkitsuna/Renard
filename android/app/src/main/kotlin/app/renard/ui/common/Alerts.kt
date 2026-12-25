package app.renard.ui.common

import android.Manifest
import android.annotation.SuppressLint
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts.RequestPermission
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.material3.FilterChip
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.renard.R
import app.renard.data.NewsRepository
import app.renard.data.StoredSession
import app.renard.data.api.ApiException
import app.renard.data.api.ToldChannels
import app.renard.notify.mayNotify
import app.renard.ui.ErrorText
import app.renard.ui.Problem
import app.renard.ui.toErrorText
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

data class AlertsState(
    /** Null until known. */
    val chosen: ToldChannels.Channel? = null,
    val busy: Boolean = false,
    val problem: ErrorText? = null,
)

/** What the user wants to be told about one channel they follow. */
class Alerts(private val scope: CoroutineScope, private val news: NewsRepository, private val session: StoredSession) {
    private val mutableState = MutableStateFlow(AlertsState())
    val state: StateFlow<AlertsState> = mutableState.asStateFlow()

    /** Shows the choice for a channel that is followed now. */
    fun load(service: String, id: String) = attempt { news.channel(session, service, id) }

    fun choose(channel: ToldChannels.Channel) = attempt { news.choose(session, channel) }

    /** The channel is not followed any more. */
    fun clear() {
        mutableState.value = AlertsState()
    }

    private fun attempt(request: suspend () -> ToldChannels.Channel) {
        if (mutableState.value.busy) return
        mutableState.update { it.copy(busy = true, problem = null) }
        scope.launch {
            try {
                mutableState.value = AlertsState(request())
            } catch (error: ApiException) {
                mutableState.update { it.copy(busy = false, problem = error.toErrorText()) }
            }
        }
    }
}

/** Switches for [alerts]; nothing until they are known. */
@Composable
fun AlertChips(alerts: Alerts) {
    val state by alerts.state.collectAsStateWithLifecycle()
    val chosen = state.chosen ?: return
    var refused by remember { mutableStateOf(false) }
    val choose = withPermission(refused = { refused = true }) { channel: ToldChannels.Channel ->
        refused = false
        alerts.choose(channel)
    }
    Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            // Twitch has no uploads.
            if (chosen.service == "youtube") {
                FilterChip(
                    selected = chosen.uploads,
                    onClick = { choose(chosen.copy(uploads = !chosen.uploads)) },
                    label = { Text(stringResource(R.string.tell_uploads)) },
                    enabled = !state.busy,
                )
            }
            FilterChip(
                selected = chosen.live,
                onClick = { choose(chosen.copy(live = !chosen.live)) },
                label = { Text(stringResource(R.string.tell_live)) },
                enabled = !state.busy,
            )
        }
        if (refused) {
            Text(
                stringResource(R.string.tell_refused),
                color = MaterialTheme.colorScheme.error,
                style = MaterialTheme.typography.bodySmall,
            )
        }
        state.problem?.let { Problem(it, Modifier, retry = { alerts.choose(chosen) }) }
    }
}

/** Asks for the permission to notify first, where Android has one. */
// Only asked where `mayNotify` can be false: from Android 13.
@SuppressLint("InlinedApi")
@Composable
private fun withPermission(
    refused: () -> Unit,
    act: (ToldChannels.Channel) -> Unit,
): (ToldChannels.Channel) -> Unit {
    val context = LocalContext.current
    var waiting by remember { mutableStateOf<ToldChannels.Channel?>(null) }
    val request = rememberLauncherForActivityResult(RequestPermission()) { granted ->
        if (granted) waiting?.let(act) else refused()
        waiting = null
    }
    return { channel ->
        // Turning the last one off needs no permission.
        if (context.mayNotify() || (!channel.uploads && !channel.live)) {
            act(channel)
        } else {
            waiting = channel
            request.launch(Manifest.permission.POST_NOTIFICATIONS)
        }
    }
}
