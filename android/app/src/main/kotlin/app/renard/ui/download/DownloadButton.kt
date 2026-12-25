package app.renard.ui.download

import android.text.format.Formatter
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.renard.R
import app.renard.data.StoredSession
import app.renard.data.api.ApiException
import app.renard.data.api.Watch
import app.renard.download.Choice
import app.renard.download.Download
import app.renard.download.Downloads
import app.renard.download.choices
import app.renard.ui.ErrorText
import app.renard.ui.Problem
import app.renard.ui.common.Confirm
import app.renard.ui.toErrorText
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.launch

data class DownloaderState(
    /** Null while loading. */
    val choices: List<Choice>? = null,
    val problem: ErrorText? = null,
)

/** A download and how many bytes of it are here, if it is on its way. */
data class Progress(val download: Download, val received: Long?)

/** Lets the user download the video [id]. */
class Downloader(
    private val scope: CoroutineScope,
    private val downloads: Downloads,
    private val session: StoredSession,
    private val id: String,
) {
    private val mutableState = MutableStateFlow(DownloaderState())
    val state: StateFlow<DownloaderState> = mutableState.asStateFlow()

    /** Null if there is no download of it. */
    val progress: StateFlow<Progress?> = combine(downloads.all, downloads.received) { all, received ->
        all?.find { it.id == id }?.let { Progress(it, received.of(id)) }
    }.stateIn(scope, SharingStarted.WhileSubscribed(), null)

    fun load() {
        mutableState.value = DownloaderState()
        scope.launch {
            mutableState.value = try {
                DownloaderState(downloads.formats(session, id).choices())
            } catch (error: ApiException) {
                DownloaderState(problem = error.toErrorText())
            }
        }
    }

    /** Starts the download, then calls [started]. */
    fun start(video: Watch, choice: Choice, started: () -> Unit) {
        scope.launch {
            if (downloads.fits(choice)) {
                downloads.add(video, choice)
                started()
            } else {
                mutableState.value = mutableState.value.copy(problem = ErrorText(R.string.download_no_room))
            }
        }
    }

    fun remove() {
        scope.launch { downloads.remove(id) }
    }
}

internal fun Pair<String, Long>?.of(id: String): Long? = this?.takeIf { it.first == id }?.second

/** Downloads [video], or tells how far that is and removes it. */
@Composable
fun DownloadButton(downloader: Downloader, video: Watch) {
    val progress by downloader.progress.collectAsStateWithLifecycle()
    var choosing by rememberSaveable { mutableStateOf(false) }
    var removing by rememberSaveable { mutableStateOf(false) }
    val current = progress
    if (choosing) ChoiceDialog(downloader, video, close = { choosing = false })
    if (removing && current != null) {
        val remove = stringResource(R.string.download_remove)
        Confirm(statusText(current), remove, act = downloader::remove, close = { removing = false })
    }
    if (current == null) {
        OutlinedButton(
            onClick = {
                downloader.load()
                choosing = true
            },
        ) { Text(stringResource(R.string.download)) }
    } else {
        OutlinedButton(onClick = { removing = true }) { Text(statusText(current)) }
    }
}

@Composable
internal fun statusText(progress: Progress): String {
    val download = progress.download
    return when (download.status) {
        Download.Status.DONE ->
            stringResource(R.string.download_done, Formatter.formatShortFileSize(LocalContext.current, download.size))
        Download.Status.FAILED -> stringResource(R.string.download_failed)
        Download.Status.WAITING -> if (progress.received == null) {
            stringResource(R.string.download_waiting)
        } else {
            stringResource(R.string.download_running, (progress.received * PERCENT / download.size).toInt())
        }
    }
}

private const val PERCENT = 100

@Composable
private fun ChoiceDialog(downloader: Downloader, video: Watch, close: () -> Unit) {
    val state by downloader.state.collectAsStateWithLifecycle()
    AlertDialog(
        onDismissRequest = close,
        title = { Text(stringResource(R.string.download)) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState())) {
                state.problem?.let { Problem(it, retry = downloader::load) }
                val choices = state.choices
                when {
                    choices == null -> if (state.problem == null) CircularProgressIndicator()
                    choices.isEmpty() -> Text(stringResource(R.string.download_nothing))
                    else -> for (choice in choices) {
                        Text(
                            "${name(choice)} · ${Formatter.formatShortFileSize(LocalContext.current, choice.size)}",
                            Modifier
                                .fillMaxWidth()
                                .clickable { downloader.start(video, choice, started = close) }
                                .padding(vertical = 12.dp),
                        )
                    }
                }
            }
        },
        confirmButton = { TextButton(onClick = close) { Text(stringResource(R.string.cancel)) } },
    )
}

/** Such as "1080p" or, above the usual rate, "1080p60". */
@Composable
private fun name(choice: Choice): String {
    val picture = choice.picture ?: return stringResource(R.string.download_only_sound)
    return "${picture.height}p${picture.fps?.takeIf { it > USUAL_FPS } ?: ""}"
}

private const val USUAL_FPS = 30
