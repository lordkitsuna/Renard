package app.renard.ui.watch

import android.text.format.DateUtils
import androidx.annotation.StringRes
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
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
import app.renard.chat.ChatPictures
import app.renard.data.LinkTarget
import app.renard.data.Queue
import app.renard.data.api.Watch
import app.renard.player.Playback
import app.renard.ui.Problem
import app.renard.ui.chat.ChatPanel
import app.renard.ui.common.Avatar
import app.renard.ui.common.CardActions
import app.renard.ui.common.CardRow
import app.renard.ui.common.RichText
import app.renard.ui.common.counted
import app.renard.ui.common.relativeTime
import app.renard.ui.download.DownloadButton

/** A YouTube video: the player, what it is about, and what to watch next. */
@Composable
fun WatchScreen(model: WatchViewModel, playback: Playback, actions: CardActions, watchIn: (id: String, list: String) -> Unit) {
    val state by model.state.collectAsStateWithLifecycle()
    val video = state.video
    var chosen by rememberSaveable { mutableStateOf<Part?>(null) }
    val part = chosen ?: if (video?.kind == "live" && model.chat != null) Part.CHAT else Part.RELATED
    val open = { target: LinkTarget ->
        if (target is LinkTarget.Moment) playback.seekTo(target.seconds.toDouble()) else actions.openLink(target)
    }
    LaunchedEffect(model) { model.shown() }
    PlayerScreen(
        playback,
        model.target,
        instead = {
            when {
                video != null -> NotPlaying(video)
                state.problem == null -> CircularProgressIndicator()
            }
        },
        chapters = video?.chapters.orEmpty().map { it.start },
        beside = {
            if (video != null) {
                Row(Modifier.padding(horizontal = 12.dp)) { PartChips(model, part, choose = { chosen = it }) }
                if (part == Part.CHAT) {
                    model.chat?.let { ChatPanel(it, ChatPictures()) }
                } else {
                    val list = part(model, video, state, part, playback, actions, open)
                    LazyColumn(contentPadding = PADDING, verticalArrangement = SPACING, content = list)
                }
            }
        },
    ) { current, wide ->
        state.problem?.let {
            Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Problem(it, retry = model::load)
                Button(onClick = model::load) { Text(stringResource(R.string.retry)) }
            }
        }
        if (video == null) return@PlayerScreen
        val chat = model.chat
        // The chat scrolls by itself, so it gets the room below the title.
        if (!wide && part == Part.CHAT && chat != null) {
            Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Row(horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) {
                    Text(
                        video.title.orEmpty(),
                        Modifier.weight(1f),
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        style = MaterialTheme.typography.titleMedium,
                    )
                    if (video.media != null) AudioOnlyChip(playback)
                }
                PartChips(model, part, choose = { chosen = it })
            }
            ChatPanel(chat, ChatPictures())
            return@PlayerScreen
        }
        val details = details(model, video, playback, actions, current?.queue, open, watchIn)
        val list = part(model, video, state, part, playback, actions, open)
        LazyColumn(contentPadding = PADDING, verticalArrangement = SPACING) {
            details()
            if (wide) return@LazyColumn
            item(key = "parts") { PartChips(model, part, choose = { chosen = it }) }
            list()
        }
    }
}

private val PADDING = PaddingValues(12.dp)
private val SPACING = Arrangement.spacedBy(16.dp)

@Composable
private fun NotPlaying(video: Watch) {
    val text = if (video.kind == "upcoming") {
        stringResource(R.string.starts, relativeTime(video.uploaded))
    } else {
        stringResource(R.string.not_playable)
    }
    Text(text, color = Color.White)
}

private enum class Part(@param:StringRes val label: Int) {
    CHAT(R.string.chat),
    RELATED(R.string.related),
    COMMENTS(R.string.comments),
    TRANSCRIPT(R.string.transcript),
}

@Composable
private fun PartChips(model: WatchViewModel, part: Part, choose: (Part) -> Unit) {
    Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        for (each in Part.entries - setOfNotNull(Part.CHAT.takeIf { model.chat == null })) {
            FilterChip(selected = part == each, onClick = { choose(each) }, label = { Text(stringResource(each.label)) })
        }
    }
}

/** The entries about the video itself. */
@Composable
private fun details(
    model: WatchViewModel,
    video: Watch,
    playback: Playback,
    actions: CardActions,
    queue: Queue?,
    open: (LinkTarget) -> Unit,
    watchIn: (id: String, list: String) -> Unit,
): LazyListScope.() -> Unit {
    var expanded by rememberSaveable { mutableStateOf(false) }
    var saving by rememberSaveable { mutableStateOf(false) }
    if (saving) SaveDialog(model.saver, close = { saving = false })
    return {
        item(key = "about") { About(video, expanded, toggle = { expanded = !expanded }, open) }
        item(key = "channel") { ChannelRow(video.channel, actions, save = { saving = true }) }
        if (video.media != null) {
            item(key = "tools") {
                Row(horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) {
                    AudioOnlyChip(playback)
                    if (video.kind == "video") DownloadButton(model.downloader, video)
                }
            }
        }
        if (queue != null) item(key = "queue") { QueueList(queue, video.id, open = { watchIn(it, queue.list) }) }
        if (video.chapters.isNotEmpty()) {
            item(key = "chapters") { Chapters(video.chapters, seek = { playback.seekTo(it.toDouble()) }) }
        }
    }
}

/** The entries of the chosen [part]; the chat is no list. */
@Composable
private fun part(
    model: WatchViewModel,
    video: Watch,
    state: WatchState,
    part: Part,
    playback: Playback,
    actions: CardActions,
    open: (LinkTarget) -> Unit,
): LazyListScope.() -> Unit {
    val comments by model.comments.state.collectAsStateWithLifecycle()
    val transcript by model.transcript.state.collectAsStateWithLifecycle()
    return {
        when (part) {
            Part.CHAT -> Unit
            Part.RELATED -> items(state.related, key = { "card:${it.key}" }) { CardRow(it, actions) }
            Part.COMMENTS -> comments(model.comments, comments, video.id, open)
            Part.TRANSCRIPT -> transcript(model.transcript, transcript, playback::seekTo)
        }
    }
}

@Composable
private fun About(video: Watch, expanded: Boolean, toggle: () -> Unit, open: (LinkTarget) -> Unit) {
    val facts = listOfNotNull(
        video.views.takeIf { it >= 0 }?.let { counted(R.plurals.views, it) },
        video.likes.takeIf { it >= 0 }?.let { counted(R.plurals.likes, it) },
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
                    counted(R.plurals.subscribers, channel.subscribers),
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

/** Several entries, and the rest of the screen stays in reach. */
private val QUEUE_HEIGHT = 280.dp
