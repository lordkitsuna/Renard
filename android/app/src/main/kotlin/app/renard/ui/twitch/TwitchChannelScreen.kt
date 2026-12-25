package app.renard.ui.twitch

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.FilterChip
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.renard.R
import app.renard.data.PlayTarget
import app.renard.data.api.TwitchStream
import app.renard.player.Playback
import app.renard.ui.Problem
import app.renard.ui.chat.ChatPanel
import app.renard.ui.chat.SendBox
import app.renard.ui.common.AlertChips
import app.renard.ui.common.Avatar
import app.renard.ui.common.CardActions
import app.renard.ui.common.CardList
import app.renard.ui.common.compact
import app.renard.ui.common.relativeTime
import app.renard.ui.watch.AudioOnlyChip
import app.renard.ui.watch.PlayerScreen

/** A Twitch channel: its stream if it is live, the chat, past broadcasts. */
@Composable
fun TwitchChannelScreen(model: TwitchChannelViewModel, playback: Playback, actions: CardActions, linkAccount: () -> Unit) {
    val state by model.state.collectAsStateWithLifecycle()
    LaunchedEffect(model) { model.shown() }
    PlayerScreen(
        playback,
        model.target,
        instead = {
            when {
                state.problem != null -> Unit
                !state.loaded -> CircularProgressIndicator()
                state.stream == null -> NotLive(model::load)
            }
        },
        beside = { Parts(model, state, actions, linkAccount) },
    ) { _, wide ->
        Column(Modifier.padding(horizontal = 12.dp, vertical = 8.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
            Header(model.target, state, model::toggleFollow)
            AlertChips(model.alerts)
            if (state.stream != null) AudioOnlyChip(playback)
            state.problem?.let {
                Problem(it, retry = model::load)
                Button(onClick = model::load) { Text(stringResource(R.string.retry)) }
            }
        }
        if (!wide) Parts(model, state, actions, linkAccount)
    }
}

/** The chat or the past broadcasts. */
@Composable
private fun ColumnScope.Parts(
    model: TwitchChannelViewModel,
    state: TwitchChannelState,
    actions: CardActions,
    linkAccount: () -> Unit,
) {
    var showChat by rememberSaveable { mutableStateOf(true) }
    Row(Modifier.padding(horizontal = 12.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        FilterChip(selected = showChat, onClick = { showChat = true }, label = { Text(stringResource(R.string.chat)) })
        FilterChip(selected = !showChat, onClick = { showChat = false }, label = { Text(stringResource(R.string.broadcasts)) })
    }
    if (!showChat) {
        val broadcasts by model.broadcasts.state.collectAsStateWithLifecycle()
        CardList(broadcasts, stringResource(R.string.broadcasts_empty), actions, model.broadcasts::more, model.broadcasts::retry)
        return
    }
    val pictures by model.pictures.collectAsStateWithLifecycle()
    ChatPanel(model.chat, pictures, Modifier.weight(1f))
    when (state.writing) {
        TwitchChannelState.Writing.OFF -> Unit
        TwitchChannelState.Writing.NEEDS_LINK ->
            TextButton(onClick = linkAccount, Modifier.fillMaxWidth()) { Text(stringResource(R.string.chat_link)) }
        TwitchChannelState.Writing.ON -> SendBox(model.sender)
    }
}

@Composable
private fun NotLive(refresh: () -> Unit) {
    Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Text(stringResource(R.string.not_live), color = Color.White)
        Button(onClick = refresh) { Text(stringResource(R.string.refresh)) }
    }
}

@Composable
private fun Header(channel: PlayTarget.TwitchChannel, state: TwitchChannelState, toggleFollow: () -> Unit) {
    val stream = state.stream
    Row(horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) {
        state.follow?.avatar?.let { Avatar(it, 40.dp) }
        Column(Modifier.weight(1f)) {
            Text(stream?.name ?: state.follow?.name ?: channel.login, style = MaterialTheme.typography.titleMedium)
            if (stream != null) About(stream)
        }
        if (state.follow == null) {
            Button(onClick = toggleFollow, enabled = state.mayFollow) { Text(stringResource(R.string.follow)) }
        } else {
            OutlinedButton(onClick = toggleFollow, enabled = state.mayFollow) { Text(stringResource(R.string.unfollow)) }
        }
    }
}

@Composable
private fun About(stream: TwitchStream) {
    Text(stream.title.orEmpty(), maxLines = 2, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.bodyMedium)
    val facts = listOfNotNull(
        stream.viewers?.let { stringResource(R.string.viewers, compact(it)) },
        stream.game,
        stream.startedMs?.let(::relativeTime),
    )
    Text(
        facts.joinToString(" · "),
        maxLines = 1,
        overflow = TextOverflow.Ellipsis,
        style = MaterialTheme.typography.bodySmall,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
    )
}
