package app.renard.ui.download

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.lifecycle.ViewModel
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewModelScope
import app.renard.R
import app.renard.data.Card
import app.renard.data.ChannelLink
import app.renard.data.PlayTarget
import app.renard.data.StoredSession
import app.renard.data.api.ApiException
import app.renard.download.Download
import app.renard.download.Downloads
import app.renard.ui.ErrorText
import app.renard.ui.Problem
import app.renard.ui.common.CardActions
import app.renard.ui.common.Removable
import app.renard.ui.common.VideoCard
import app.renard.ui.toErrorText
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.launch

/** The videos on this device and those on their way. */
class DownloadsViewModel(private val downloads: Downloads, private val session: StoredSession) : ViewModel() {
    /** Null until read. */
    val list: StateFlow<List<Progress>?> = combine(downloads.all, downloads.received) { all, received ->
        all?.map { Progress(it, received.of(it.id)) }
    }.stateIn(viewModelScope, SharingStarted.WhileSubscribed(), null)

    private val mutableProblem = MutableStateFlow<ErrorText?>(null)
    val problem: StateFlow<ErrorText?> = mutableProblem.asStateFlow()

    fun card(download: Download): Card.Video {
        val video = download.video
        return Card.Video(
            key = video.id,
            title = video.title.orEmpty(),
            thumbnail = downloads.thumbnail(video.id).takeIf { download.status == Download.Status.DONE }?.path ?: video.thumbnail,
            channel = video.channel.name?.let { ChannelLink(video.channel.id, it, avatar = null) },
            status = Card.Status.VIDEO,
            duration = video.duration.takeIf { it > 0 },
            views = null,
            viewers = null,
            time = video.uploaded.takeIf { it > 0 },
            timeText = null,
            membersOnly = false,
            target = PlayTarget.YouTube(video.id),
        )
    }

    fun remove(id: String) {
        viewModelScope.launch { downloads.remove(id) }
    }

    fun retry(id: String) {
        viewModelScope.launch {
            mutableProblem.value = try {
                downloads.retry(session, id)
                null
            } catch (error: ApiException) {
                error.toErrorText()
            }
        }
    }
}

@Composable
fun DownloadList(model: DownloadsViewModel, actions: CardActions) {
    val list by model.list.collectAsStateWithLifecycle()
    val problem by model.problem.collectAsStateWithLifecycle()
    val entries = list ?: return
    Column {
        problem?.let { Problem(it, Modifier.padding(horizontal = 12.dp), retry = {}) }
        if (entries.isEmpty()) {
            Text(
                stringResource(R.string.downloads_empty),
                Modifier.padding(24.dp),
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        LazyVerticalGrid(
            columns = GridCells.Adaptive(minSize = 300.dp),
            modifier = Modifier.fillMaxSize(),
            contentPadding = PaddingValues(12.dp),
            horizontalArrangement = Arrangement.spacedBy(16.dp),
            verticalArrangement = Arrangement.spacedBy(20.dp),
        ) {
            items(entries, key = { it.download.id }) { Entry(it, model, actions) }
        }
    }
}

@Composable
private fun Entry(progress: Progress, model: DownloadsViewModel, actions: CardActions) {
    val download = progress.download
    Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
        Removable(remove = { model.remove(download.id) }) { VideoCard(model.card(download), actions) }
        Text(
            statusText(progress),
            Modifier.padding(horizontal = 4.dp),
            color = if (download.status == Download.Status.FAILED) {
                MaterialTheme.colorScheme.error
            } else {
                MaterialTheme.colorScheme.onSurfaceVariant
            },
            style = MaterialTheme.typography.bodySmall,
        )
        if (progress.received != null) {
            LinearProgressIndicator(progress = { progress.received.toFloat() / download.size }, Modifier.fillMaxWidth())
        }
        if (download.status == Download.Status.FAILED) {
            TextButton(onClick = { model.retry(download.id) }) { Text(stringResource(R.string.retry)) }
        }
    }
}
