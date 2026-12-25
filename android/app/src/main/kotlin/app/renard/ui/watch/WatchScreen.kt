package app.renard.ui.watch

import android.graphics.Rect
import android.text.format.DateUtils
import androidx.annotation.StringRes
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.FilterChip
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toAndroidRect
import androidx.compose.ui.layout.boundsInWindow
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.roundToIntRect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.renard.R
import app.renard.data.LinkTarget
import app.renard.data.Queue
import app.renard.data.api.Watch
import app.renard.player.Playback
import app.renard.ui.Problem
import app.renard.ui.common.Avatar
import app.renard.ui.common.CardActions
import app.renard.ui.common.CardRow
import app.renard.ui.common.RichText
import app.renard.ui.common.compact
import app.renard.ui.common.relativeTime
import app.renard.ui.common.segmentName

/** A YouTube video: the player, what it is about, and what to watch next. */
@Composable
fun WatchScreen(model: WatchViewModel, playback: Playback, actions: CardActions, watchIn: (id: String, list: String) -> Unit) {
    val state by model.state.collectAsStateWithLifecycle()
    val now by playback.now.collectAsStateWithLifecycle()
    var chosen by rememberSaveable { mutableStateOf(false) }
    val video = state.video
    LaunchedEffect(model) { model.shown() }
    // Another video may still play while this one loads.
    val current = now?.takeIf { it.video.id == video?.id }
    var picture by remember { mutableStateOf<Rect?>(null) }
    val small = pictureInPicture(playing = current?.playing == true, picture, closed = playback.player::pause)
    val window = LocalWindowInfo.current.containerDpSize
    val sideways = window.width > window.height && window.height < COMPACT_HEIGHT
    val fullscreen = current != null && (chosen || sideways)
    if (fullscreen && !small && chosen) Fullscreen(leave = { chosen = false })

    val filling = fullscreen || small
    Column(if (filling) Modifier.fillMaxSize().background(Color.Black) else Modifier.fillMaxSize().safeDrawingPadding()) {
        Box(
            if (filling) Modifier.fillMaxSize() else Modifier.fillMaxWidth().aspectRatio(16f / 9f).background(Color.Black),
            contentAlignment = Alignment.Center,
        ) {
            when {
                video != null && current != null -> {
                    VideoSurface(playback, video, chosen, controls = !small && !current.failed, { chosen = it }, Modifier.matchParentSize().onGloballyPositioned {
                        if (!small) picture = it.boundsInWindow().roundToIntRect().toAndroidRect()
                    })
                    val offer = current.offer
                    if (current.failed && !small) {
                        Failed(playback::retry)
                    } else if (offer != null && !small) {
                        // Above the player's time bar.
                        Button(
                            onClick = playback::skipOffered,
                            modifier = Modifier.align(Alignment.BottomEnd).padding(end = 16.dp, bottom = 72.dp),
                        ) { Text(stringResource(R.string.skip, stringResource(segmentName(offer.category)))) }
                    }
                }
                video != null -> NotPlaying(video)
                state.problem == null -> CircularProgressIndicator()
            }
        }
        if (filling) return@Column
        state.problem?.let {
            Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Problem(it, retry = model::load)
                Button(onClick = model::load) { Text(stringResource(R.string.retry)) }
            }
        }
        if (video != null) Details(model, video, state, playback, actions, current?.queue, watchIn)
    }
}

@Composable
private fun NotPlaying(video: Watch) {
    val text = if (video.kind == "upcoming") {
        stringResource(R.string.starts, relativeTime(video.uploaded))
    } else {
        stringResource(R.string.not_playable)
    }
    Text(text, color = Color.White)
}

@Composable
private fun Failed(retry: () -> Unit) {
    Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Text(stringResource(R.string.playback_failed), color = Color.White, textAlign = TextAlign.Center)
        Button(onClick = retry) { Text(stringResource(R.string.retry)) }
    }
}

private enum class Part(@param:StringRes val label: Int) {
    RELATED(R.string.related),
    COMMENTS(R.string.comments),
    TRANSCRIPT(R.string.transcript),
}

@Composable
private fun Details(
    model: WatchViewModel,
    video: Watch,
    state: WatchState,
    playback: Playback,
    actions: CardActions,
    queue: Queue?,
    watchIn: (id: String, list: String) -> Unit,
) {
    var expanded by rememberSaveable { mutableStateOf(false) }
    var saving by rememberSaveable { mutableStateOf(false) }
    if (saving) SaveDialog(model.saver, close = { saving = false })
    var part by rememberSaveable { mutableStateOf(Part.RELATED) }
    val comments by model.comments.state.collectAsStateWithLifecycle()
    val transcript by model.transcript.state.collectAsStateWithLifecycle()
    val open = { target: LinkTarget ->
        when (target) {
            is LinkTarget.Moment -> playback.seekTo(target.seconds.toDouble())
            is LinkTarget.Video -> actions.watch(target.id)
            is LinkTarget.Channel -> actions.openChannel(target.id)
            is LinkTarget.Playlist -> actions.openPlaylist(target.id)
            is LinkTarget.Web -> actions.openWeb(target.url)
        }
    }
    LazyColumn(contentPadding = PaddingValues(12.dp), verticalArrangement = Arrangement.spacedBy(16.dp)) {
        item(key = "about") { About(video, expanded, toggle = { expanded = !expanded }, open) }
        item(key = "channel") { ChannelRow(video.channel, actions, save = { saving = true }) }
        if (queue != null) item(key = "queue") { QueueList(queue, video.id, open = { watchIn(it, queue.list) }) }
        if (video.chapters.isNotEmpty()) {
            item(key = "chapters") { Chapters(video.chapters, seek = { playback.seekTo(it.toDouble()) }) }
        }
        item(key = "parts") {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                for (each in Part.entries) {
                    FilterChip(selected = part == each, onClick = { part = each }, label = { Text(stringResource(each.label)) })
                }
            }
        }
        when (part) {
            Part.RELATED -> items(state.related, key = { "card:${it.key}" }) { CardRow(it, actions) }
            Part.COMMENTS -> comments(model.comments, comments, video.id, open)
            Part.TRANSCRIPT -> transcript(model.transcript, transcript, playback::seekTo)
        }
    }
}

@Composable
private fun About(video: Watch, expanded: Boolean, toggle: () -> Unit, open: (LinkTarget) -> Unit) {
    val facts = listOfNotNull(
        video.views.takeIf { it >= 0 }?.let { stringResource(R.string.views, compact(it)) },
        video.likes.takeIf { it >= 0 }?.let { stringResource(R.string.likes, compact(it)) },
        video.uploaded.takeIf { it > 0 }?.let(::relativeTime),
    )
    Column(Modifier.fillMaxWidth().clickable(onClick = toggle), verticalArrangement = Arrangement.spacedBy(4.dp)) {
        Text(video.title.orEmpty(), style = MaterialTheme.typography.titleLarge)
        Text(
            facts.joinToString(" · "),
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        val description = video.description.orEmpty()
        if (description.isNotBlank()) {
            RichText(description, video.id, open, maxLines = if (expanded) Int.MAX_VALUE else 2)
        }
    }
}

@Composable
private fun ChannelRow(channel: Watch.Channel, actions: CardActions, save: () -> Unit) {
    val id = channel.id
    Row(
        Modifier.fillMaxWidth().clickable(enabled = id != null) { id?.let(actions.openChannel) },
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Avatar(channel.avatar, 40.dp)
        Column(Modifier.weight(1f)) {
            Text(channel.name.orEmpty(), style = MaterialTheme.typography.titleSmall)
            if (channel.subscribers >= 0) {
                Text(
                    stringResource(R.string.subscribers, compact(channel.subscribers)),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
        OutlinedButton(onClick = save) { Text(stringResource(R.string.save)) }
    }
}

/** Where the video is in its playlist; tapping that shows the videos. */
@Composable
private fun QueueList(queue: Queue, current: String, open: (String) -> Unit) {
    var shown by rememberSaveable { mutableStateOf(false) }
    val position = queue.videos.indexOfFirst { it.youTubeId == current } + 1
    Column(Modifier.fillMaxWidth()) {
        Text(
            stringResource(R.string.queue_position, queue.name, position, queue.videos.size),
            Modifier.fillMaxWidth().clickable { shown = !shown }.padding(vertical = 8.dp),
            style = MaterialTheme.typography.titleMedium,
        )
        if (!shown) return@Column
        LazyColumn(
            Modifier.heightIn(max = QUEUE_HEIGHT),
            state = rememberLazyListState(initialFirstVisibleItemIndex = maxOf(position - 1, 0)),
        ) {
            items(queue.videos, key = { it.key }) { video ->
                val id = video.youTubeId ?: return@items
                Text(
                    video.title,
                    Modifier.fillMaxWidth().clickable(enabled = id != current) { open(id) }.padding(vertical = 10.dp),
                    color = if (id == current) MaterialTheme.colorScheme.primary else Color.Unspecified,
                    maxLines = 2,
                )
            }
        }
    }
}

@Composable
private fun Chapters(chapters: List<Watch.Chapter>, seek: (Long) -> Unit) {
    var open by rememberSaveable { mutableStateOf(false) }
    Column(Modifier.fillMaxWidth()) {
        Text(
            "${stringResource(R.string.chapters)} (${chapters.size})",
            Modifier.fillMaxWidth().clickable { open = !open }.padding(vertical = 8.dp),
            style = MaterialTheme.typography.titleMedium,
        )
        if (!open) return@Column
        for (chapter in chapters) {
            Row(
                Modifier.fillMaxWidth().clickable { seek(chapter.start) }.padding(vertical = 8.dp),
                horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                Text(DateUtils.formatElapsedTime(chapter.start), color = MaterialTheme.colorScheme.primary)
                Text(chapter.title.orEmpty())
            }
        }
    }
}

/** Below this a phone lies on its side. */
private val COMPACT_HEIGHT = 480.dp

/** Several entries, and the rest of the screen stays in reach. */
private val QUEUE_HEIGHT = 280.dp
