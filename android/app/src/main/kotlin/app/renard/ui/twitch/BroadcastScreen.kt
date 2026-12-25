package app.renard.ui.twitch

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.renard.R
import app.renard.data.PlayTarget
import app.renard.data.api.TwitchVideo
import app.renard.player.Playback
import app.renard.ui.Problem
import app.renard.ui.chat.ChatPanel
import app.renard.ui.common.CardActions
import app.renard.ui.common.relativeTime
import app.renard.ui.watch.AudioOnlyChip
import app.renard.ui.watch.PlayerScreen

/** A past broadcast of a Twitch channel, with the chat as it was. */
@Composable
fun BroadcastScreen(model: BroadcastViewModel, playback: Playback, actions: CardActions) {
    val state by model.state.collectAsStateWithLifecycle()
    LaunchedEffect(model) { model.shown() }
    PlayerScreen(
        playback,
        model.target,
        instead = { if (state.problem == null) CircularProgressIndicator() },
        beside = { if (state.video != null) ChatPanel(model.chat, state.pictures, Modifier.weight(1f)) },
    ) { _, wide ->
        state.problem?.let {
            Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Problem(it, retry = model::load)
                Button(onClick = model::load) { Text(stringResource(R.string.retry)) }
            }
        }
        val video = state.video ?: return@PlayerScreen
        About(video, playback, openChannel = { actions.play(PlayTarget.TwitchChannel(video.channel)) })
        if (!wide) ChatPanel(model.chat, state.pictures, Modifier.weight(1f))
    }
}

@Composable
private fun About(video: TwitchVideo, playback: Playback, openChannel: () -> Unit) {
    val quiet = MaterialTheme.colorScheme.onSurfaceVariant
    Column(Modifier.padding(horizontal = 12.dp, vertical = 8.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
        Text(video.title.orEmpty(), maxLines = 2, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.titleMedium)
        Text(video.channel, Modifier.clickable(onClick = openChannel), color = MaterialTheme.colorScheme.primary)
        val facts = listOfNotNull(
            video.createdAt?.let(::relativeTime),
            video.expiresAt?.let { stringResource(R.string.broadcast_expires, relativeTime(it)) },
            stringResource(R.string.broadcast_muted).takeIf { video.mutedSegments.isNotEmpty() },
        )
        Row(horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) {
            Text(facts.joinToString(" · "), Modifier.weight(1f), style = MaterialTheme.typography.bodySmall, color = quiet)
            AudioOnlyChip(playback)
        }
    }
}
