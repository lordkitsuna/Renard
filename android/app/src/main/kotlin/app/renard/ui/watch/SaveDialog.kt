package app.renard.ui.watch

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.renard.R
import app.renard.data.LibraryRepository
import app.renard.data.StoredSession
import app.renard.data.api.ApiException
import app.renard.data.api.OwnPlaylist
import app.renard.ui.ErrorText
import app.renard.ui.Problem
import app.renard.ui.toErrorText
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch

data class SaveState(
    /** Null while loading. */
    val playlists: List<OwnPlaylist>? = null,
    /** The name of the playlist that has the video now. */
    val savedTo: String? = null,
    val error: ErrorText? = null,
)

/** Puts the video [id] into one of the user's playlists. */
class Saver(
    private val scope: CoroutineScope,
    private val library: LibraryRepository,
    private val session: StoredSession,
    private val id: String,
) {
    private val mutableState = MutableStateFlow(SaveState())
    val state: StateFlow<SaveState> = mutableState.asStateFlow()

    fun load() {
        mutableState.value = SaveState()
        attempt { SaveState(library.ownPlaylists(session)) }
    }

    fun save(playlist: OwnPlaylist) {
        mutableState.value = SaveState()
        attempt {
            library.addToPlaylist(session, playlist.id, id)
            SaveState(emptyList(), savedTo = playlist.name)
        }
    }

    private fun attempt(request: suspend () -> SaveState) {
        scope.launch {
            mutableState.value = try {
                request()
            } catch (error: ApiException) {
                SaveState(emptyList(), error = error.toErrorText())
            }
        }
    }
}

@Composable
fun SaveDialog(saver: Saver, close: () -> Unit) {
    val state by saver.state.collectAsStateWithLifecycle()
    LaunchedEffect(saver) { saver.load() }
    AlertDialog(
        onDismissRequest = close,
        title = { Text(stringResource(R.string.save_to)) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState())) {
                val playlists = state.playlists
                when {
                    state.error != null -> Problem(state.error!!, retry = saver::load)
                    state.savedTo != null -> Text(stringResource(R.string.saved_to, state.savedTo!!))
                    playlists == null -> CircularProgressIndicator()
                    playlists.isEmpty() -> Text(stringResource(R.string.playlists_empty))
                    else -> for (playlist in playlists) {
                        Text(playlist.name, Modifier.fillMaxWidth().clickable { saver.save(playlist) }.padding(vertical = 12.dp))
                    }
                }
            }
        },
        confirmButton = { TextButton(onClick = close) { Text(stringResource(R.string.close)) } },
    )
}
