package app.renard.ui.twitch

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.foundation.text.input.clearText
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedSecureTextField
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.renard.R
import app.renard.data.PlayTarget
import app.renard.data.api.LinkStart
import app.renard.data.twitchLogin
import app.renard.ui.Problem
import app.renard.ui.common.CardActions

/** Finding a Twitch channel, and the user's own Twitch account. */
@Composable
fun TwitchAccountScreen(model: TwitchAccountViewModel, actions: CardActions, back: () -> Unit) {
    val state by model.state.collectAsStateWithLifecycle()
    Column(
        Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(horizontal = 16.dp, vertical = 8.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        IconButton(onClick = back) { Icon(painterResource(R.drawable.ic_back), stringResource(R.string.back)) }
        FindChannel(open = { actions.play(PlayTarget.TwitchChannel(it)) })
        if (state.busy) LinearProgressIndicator(Modifier.fillMaxWidth())
        state.problem?.let { Problem(it, retry = model::load) }
        val me = state.me ?: return@Column
        if (me.server.features.twitchChatSend) ChatAccount(state, me.twitch.linkedLogin, model, actions.openWeb)
        if (me.server.features.twitchAdFree) AdFree(state, me.twitch.adFreeLogin, model)
    }
}

@Composable
private fun FindChannel(open: (login: String) -> Unit) {
    var name by rememberSaveable { mutableStateOf("") }
    val login = twitchLogin(name)
    Text(stringResource(R.string.twitch_find), style = MaterialTheme.typography.titleLarge)
    OutlinedTextField(
        value = name,
        onValueChange = { name = it },
        modifier = Modifier.fillMaxWidth(),
        label = { Text(stringResource(R.string.twitch_channel)) },
        keyboardOptions = KeyboardOptions(autoCorrectEnabled = false),
        singleLine = true,
    )
    Button(onClick = { login?.let(open) }, enabled = login != null) { Text(stringResource(R.string.twitch_open)) }
}

@Composable
private fun ChatAccount(state: TwitchAccountState, login: String?, model: TwitchAccountViewModel, openWeb: (String) -> Unit) {
    Text(stringResource(R.string.twitch_chat), style = MaterialTheme.typography.titleLarge)
    Text(stringResource(R.string.twitch_chat_hint))
    if (login != null) {
        Text(stringResource(R.string.twitch_linked, login), color = MaterialTheme.colorScheme.primary)
        OutlinedButton(onClick = model::unlink, enabled = !state.busy) { Text(stringResource(R.string.twitch_unlink)) }
        return
    }
    if (state.linkFailed) Text(stringResource(R.string.twitch_link_failed), color = MaterialTheme.colorScheme.error)
    val link = state.link
    if (link == null) {
        Button(onClick = model::startLink, enabled = !state.busy) { Text(stringResource(R.string.twitch_link)) }
        return
    }
    Text(stringResource(R.string.twitch_code))
    SelectionContainer { Text(link.userCode, style = MaterialTheme.typography.headlineMedium) }
    Button(onClick = { openWeb(link.page()) }) { Text(stringResource(R.string.twitch_code_open)) }
}

/** Where to enter the code: only ever a page of Twitch. */
private fun LinkStart.page(): String =
    verificationUri.takeIf { uri -> TWITCH_PAGES.any(uri::startsWith) } ?: "https://www.twitch.tv/activate"

private val TWITCH_PAGES = listOf("https://www.twitch.tv/", "https://id.twitch.tv/")

@Composable
private fun AdFree(state: TwitchAccountState, login: String?, model: TwitchAccountViewModel) {
    // Not saved with the screen's state: that would write it to storage.
    val token = remember { TextFieldState() }
    Text(stringResource(R.string.adfree), style = MaterialTheme.typography.titleLarge)
    Text(stringResource(R.string.adfree_risk))
    if (login != null) {
        Text(stringResource(R.string.adfree_saved, login), color = MaterialTheme.colorScheme.primary)
        OutlinedButton(onClick = model::removeToken, enabled = !state.busy) { Text(stringResource(R.string.adfree_remove)) }
    }
    Text(stringResource(R.string.adfree_hint), color = MaterialTheme.colorScheme.onSurfaceVariant)
    OutlinedSecureTextField(
        state = token,
        modifier = Modifier.fillMaxWidth(),
        label = { Text(stringResource(R.string.adfree_token)) },
        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password),
    )
    Button(onClick = { model.saveToken(token.text.toString(), saved = token::clearText) }, enabled = token.text.isNotBlank() && !state.busy) {
        Text(stringResource(if (login == null) R.string.adfree_save else R.string.adfree_replace))
    }
}
