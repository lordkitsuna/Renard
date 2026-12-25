package app.renard.ui.channel

import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material3.Button
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.renard.R
import app.renard.data.api.ChannelPage
import app.renard.ui.Problem
import app.renard.ui.common.AlertChips
import app.renard.ui.common.Avatar
import app.renard.ui.common.CardActions
import app.renard.ui.common.CardList
import app.renard.ui.common.compact

/** A YouTube channel: subscribe, and its videos and other tabs. */
@Composable
fun ChannelScreen(model: ChannelViewModel, actions: CardActions, back: () -> Unit, modifier: Modifier = Modifier) {
    val state by model.state.collectAsStateWithLifecycle()
    val list by model.list.state.collectAsStateWithLifecycle()
    Column(modifier) {
        IconButton(onClick = back) {
            Icon(painterResource(R.drawable.ic_back), contentDescription = stringResource(R.string.back))
        }
        CardList(
            state = list,
            empty = stringResource(R.string.channel_empty),
            actions = actions,
            more = model.list::more,
            retry = model.list::retry,
        ) {
            state.channel?.let { channel ->
                item(key = "header", span = { GridItemSpan(maxLineSpan) }) {
                    Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                        Header(channel, state, model::toggleSubscribed)
                        state.problem?.let { Problem(it, retry = model::toggleSubscribed) }
                        AlertChips(model.alerts)
                        Tabs(channel.tabs, state.tab, model::openTab)
                    }
                }
            }
        }
    }
}

@Composable
private fun Header(channel: ChannelPage, state: ChannelState, toggle: () -> Unit) {
    Row(verticalAlignment = Alignment.CenterVertically) {
        Avatar(channel.avatarUrl, 64.dp)
        Spacer(Modifier.width(16.dp))
        Column(Modifier.weight(1f)) {
            Text(
                channel.name.orEmpty(),
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
                style = MaterialTheme.typography.titleLarge,
            )
            if (channel.subscriberCount >= 0) {
                Text(
                    stringResource(R.string.subscribers, compact(channel.subscriberCount)),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
        when (state.subscribed) {
            null -> Unit
            true -> OutlinedButton(onClick = toggle, enabled = !state.changing) {
                Text(stringResource(R.string.unsubscribe))
            }
            false -> Button(onClick = toggle, enabled = !state.changing) { Text(stringResource(R.string.subscribe)) }
        }
    }
}

@Composable
private fun Tabs(tabs: List<ChannelPage.Tab>, chosen: ChannelPage.Tab?, open: (ChannelPage.Tab?) -> Unit) {
    if (tabs.isEmpty()) return
    Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        FilterChip(
            selected = chosen == null,
            onClick = { open(null) },
            label = { Text(stringResource(R.string.tab_videos)) },
        )
        for (tab in tabs) {
            // The server names them in lowercase: "shorts", "playlists".
            val name = tab.name.replaceFirstChar(Char::uppercase)
            FilterChip(selected = chosen == tab, onClick = { open(tab) }, label = { Text(name) })
        }
    }
}
