package app.renard.ui.library

import androidx.annotation.StringRes
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.selection.toggleable
import androidx.compose.material3.Button
import androidx.compose.material3.FilterChip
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
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.renard.R
import app.renard.ui.Problem
import app.renard.ui.common.CardActions
import app.renard.ui.common.CardList
import app.renard.ui.common.CardRow
import app.renard.ui.common.Confirm
import app.renard.ui.common.NameDialog
import app.renard.ui.common.Removable
import app.renard.ui.download.DownloadList
import app.renard.ui.download.DownloadsViewModel

private enum class Part(@param:StringRes val label: Int) {
    PLAYLISTS(R.string.playlists),
    HISTORY(R.string.history),

    /** The only one that needs no network. */
    DOWNLOADS(R.string.downloads),
}

@Composable
fun LibraryScreen(model: LibraryViewModel, downloads: DownloadsViewModel, actions: CardActions) {
    val state by model.state.collectAsStateWithLifecycle()
    var part by rememberSaveable { mutableStateOf(Part.PLAYLISTS) }
    LaunchedEffect(model) { model.refresh() }
    Column {
        Row(Modifier.padding(horizontal = 12.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            for (each in Part.entries) {
                FilterChip(selected = part == each, onClick = { part = each }, label = { Text(stringResource(each.label)) })
            }
        }
        if (part == Part.DOWNLOADS) {
            DownloadList(downloads, actions)
            return
        }
        state.problem?.let { Problem(it, Modifier.padding(horizontal = 12.dp), retry = model::refresh) }
        if (part == Part.HISTORY) History(model, state.recording, actions) else Playlists(model, actions)
    }
}

@Composable
private fun Playlists(model: LibraryViewModel, actions: CardActions) {
    val list by model.playlists.state.collectAsStateWithLifecycle()
    var naming by rememberSaveable { mutableStateOf(false) }
    val title = stringResource(R.string.playlist_new)
    if (naming) NameDialog(title, name = "", save = model::create, close = { naming = false })
    CardList(list, stringResource(R.string.playlists_empty), actions, model.playlists::more, model.playlists::retry) {
        item(key = "new", span = { GridItemSpan(maxLineSpan) }) {
            Row { Button(onClick = { naming = true }) { Text(title) } }
        }
    }
}

@Composable
private fun History(model: LibraryViewModel, recording: Boolean?, actions: CardActions) {
    val list by model.history.state.collectAsStateWithLifecycle()
    var clearing by rememberSaveable { mutableStateOf(false) }
    if (clearing) {
        Confirm(
            stringResource(R.string.history_clear_question),
            stringResource(R.string.history_clear),
            act = model::clearHistory,
            close = { clearing = false },
        )
    }
    CardList(
        list,
        stringResource(R.string.history_empty),
        actions,
        model.history::more,
        model.history::retry,
        card = { card -> Removable(remove = { model.forget(card) }) { CardRow(card, actions) } },
    ) {
        item(key = "controls", span = { GridItemSpan(maxLineSpan) }) {
            Column {
                if (recording != null) {
                    Row(
                        Modifier.fillMaxWidth().toggleable(recording, role = Role.Switch, onValueChange = model::setRecording),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text(stringResource(R.string.history_record), Modifier.weight(1f))
                        Switch(checked = recording, onCheckedChange = null)
                    }
                }
                if (list.cards.isNotEmpty()) {
                    TextButton(onClick = { clearing = true }) { Text(stringResource(R.string.history_clear)) }
                }
            }
        }
    }
}
