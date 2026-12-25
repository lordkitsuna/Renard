package app.renard.ui.library

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.selection.toggleable
import androidx.compose.material3.Button
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Switch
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
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.renard.R
import app.renard.data.Card
import app.renard.data.api.PlaylistPage
import app.renard.ui.Problem
import app.renard.ui.common.CardActions
import app.renard.ui.common.CardList
import app.renard.ui.common.CardRow
import app.renard.ui.common.Confirm
import app.renard.ui.common.NameDialog
import app.renard.ui.common.Removable
import app.renard.ui.common.compact

/** A playlist; [actions] plays its videos as part of it. */
@Composable
fun PlaylistScreen(model: PlaylistViewModel, actions: CardActions, back: () -> Unit) {
    val state by model.state.collectAsStateWithLifecycle()
    val list by model.list.state.collectAsStateWithLifecycle()
    LaunchedEffect(state.deleted) { if (state.deleted) back() }
    Column {
        IconButton(onClick = back) { Icon(painterResource(R.drawable.ic_back), stringResource(R.string.back)) }
        CardList(
            list,
            stringResource(R.string.playlist_empty),
            actions,
            model.list::more,
            model.list::retry,
            card = { card ->
                if (state.own) Removable(remove = { model.remove(card) }) { CardRow(card, actions) } else CardRow(card, actions)
            },
        ) {
            val playlist = state.playlist ?: return@CardList
            item(key = "header", span = { GridItemSpan(maxLineSpan) }) {
                val first = list.cards.firstOrNull() as? Card.Video
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Title(playlist)
                    if (first != null) {
                        Button(onClick = { actions.play(first.target) }) { Text(stringResource(R.string.play_all)) }
                    }
                    state.remember?.let { Remember(it, model::setRemember) }
                    if (state.own) OwnerActions(playlist.name.orEmpty(), model)
                    state.problem?.let { Problem(it, retry = {}) }
                }
            }
        }
    }
}

@Composable
private fun Title(playlist: PlaylistPage) {
    val facts = listOfNotNull(
        playlist.uploader,
        playlist.videos.takeIf { it >= 0 }?.let { stringResource(R.string.video_count, compact(it)) },
    )
    Text(playlist.name.orEmpty(), style = MaterialTheme.typography.titleLarge)
    Text(facts.joinToString(" · "), color = MaterialTheme.colorScheme.onSurfaceVariant)
}

@Composable
private fun Remember(on: Boolean, change: (Boolean) -> Unit) {
    Row(
        Modifier.fillMaxWidth().toggleable(on, role = Role.Switch, onValueChange = change),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(stringResource(R.string.playlist_remember), Modifier.weight(1f))
        Switch(checked = on, onCheckedChange = null)
    }
}

@Composable
private fun OwnerActions(name: String, model: PlaylistViewModel) {
    var naming by rememberSaveable { mutableStateOf(false) }
    var deleting by rememberSaveable { mutableStateOf(false) }
    val rename = stringResource(R.string.playlist_rename)
    val delete = stringResource(R.string.playlist_delete)
    if (naming) NameDialog(rename, name, save = model::rename, close = { naming = false })
    if (deleting) {
        Confirm(stringResource(R.string.playlist_delete_question, name), delete, act = model::delete, close = { deleting = false })
    }
    Row {
        TextButton(onClick = { naming = true }) { Text(rename) }
        TextButton(onClick = { deleting = true }) { Text(delete) }
    }
}
