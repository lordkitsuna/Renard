package app.renard.ui.chat

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Button
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.renard.R
import app.renard.data.api.ApiException
import app.renard.ui.ErrorText
import app.renard.ui.Problem
import app.renard.ui.toErrorText
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch

data class SendState(val busy: Boolean = false, val problem: ErrorText? = null)

/** Writes in a chat, one message at a time. */
class ChatSender(private val scope: CoroutineScope, private val send: suspend (String) -> Unit) {
    private val mutableState = MutableStateFlow(SendState())
    val state: StateFlow<SendState> = mutableState.asStateFlow()

    /** Sends [text], then calls [sent]. */
    fun send(text: String, sent: () -> Unit) {
        if (mutableState.value.busy || text.isBlank()) return
        mutableState.value = SendState(busy = true)
        scope.launch {
            mutableState.value = try {
                send(text)
                sent()
                SendState()
            } catch (error: ApiException) {
                SendState(problem = error.toErrorText())
            }
        }
    }
}

@Composable
fun SendBox(sender: ChatSender) {
    val state by sender.state.collectAsStateWithLifecycle()
    var text by rememberSaveable { mutableStateOf("") }
    val send = { sender.send(text) { text = "" } }
    Column(Modifier.padding(horizontal = 12.dp, vertical = 4.dp)) {
        state.problem?.let { Problem(it, retry = send) }
        Row(
            Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            OutlinedTextField(
                value = text,
                onValueChange = { text = it.take(MAX_MESSAGE) },
                modifier = Modifier.weight(1f),
                placeholder = { Text(stringResource(R.string.chat_write)) },
                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Send),
                keyboardActions = KeyboardActions(onSend = { send() }),
                maxLines = 3,
            )
            Button(onClick = send, enabled = text.isNotBlank() && !state.busy) { Text(stringResource(R.string.chat_send)) }
        }
    }
}

/** The most characters the server takes. */
private const val MAX_MESSAGE = 500
