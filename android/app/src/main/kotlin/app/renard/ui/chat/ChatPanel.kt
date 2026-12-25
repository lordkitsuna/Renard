package app.renard.ui.chat

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.text.InlineTextContent
import androidx.compose.foundation.text.appendInlineContent
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.Placeholder
import androidx.compose.ui.text.PlaceholderVerticalAlign
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import androidx.lifecycle.compose.LifecycleStartEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.renard.R
import app.renard.chat.Chat
import app.renard.chat.ChatLine
import app.renard.chat.ChatLog
import app.renard.chat.ChatPictures
import app.renard.chat.ChatState
import app.renard.chat.Piece
import app.renard.chat.pieces
import app.renard.data.api.RoomState
import coil3.compose.AsyncImage
import kotlinx.coroutines.launch

/** A chat with its newest line at the bottom; it runs while it is shown. */
@Composable
fun ChatPanel(chat: Chat, pictures: ChatPictures, modifier: Modifier = Modifier) {
    val state by chat.state.collectAsStateWithLifecycle()
    LifecycleStartEffect(chat) {
        chat.start()
        onStopOrDispose { chat.stop() }
    }
    Column(modifier) {
        val notes = listOfNotNull(statusText(state)) + roomTexts(state.log.room)
        if (notes.isNotEmpty()) {
            Text(
                notes.joinToString(" · "),
                Modifier.padding(horizontal = 12.dp, vertical = 4.dp),
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                style = MaterialTheme.typography.bodySmall,
            )
        }
        Lines(state.log.lines, pictures, Modifier.weight(1f))
    }
}

@Composable
private fun Lines(lines: List<ChatLine>, pictures: ChatPictures, modifier: Modifier) {
    val list = rememberLazyListState()
    // New lines move the view only while the user has not scrolled up.
    var following by remember { mutableStateOf(true) }
    LaunchedEffect(list) {
        snapshotFlow { list.isScrollInProgress }.collect { scrolling ->
            if (!scrolling) following = !list.canScrollBackward
        }
    }
    LaunchedEffect(lines.lastOrNull()?.key) { if (following && !list.isScrollInProgress) list.scrollToItem(0) }
    val scope = rememberCoroutineScope()
    Box(modifier.fillMaxSize()) {
        LazyColumn(
            Modifier.fillMaxSize(),
            state = list,
            reverseLayout = true,
            contentPadding = PaddingValues(horizontal = 12.dp, vertical = 8.dp),
            verticalArrangement = Arrangement.spacedBy(6.dp, Alignment.Bottom),
        ) {
            items(lines.asReversed(), key = { it.key }) { Line(it, pictures) }
        }
        if (!following) {
            FilledTonalButton(
                onClick = {
                    following = true
                    scope.launch { list.scrollToItem(0) }
                },
                Modifier.align(Alignment.BottomCenter).padding(8.dp),
            ) { Text(stringResource(R.string.chat_newest)) }
        }
    }
}

@Composable
private fun Line(line: ChatLine, pictures: ChatPictures) {
    when (line) {
        is ChatLine.Message -> Message(line, pictures)
        is ChatLine.Notice -> Notice(line.text)
        is ChatLine.Emptied -> Notice(stringResource(R.string.chat_emptied))
    }
}

@Composable
private fun Notice(text: String) {
    Text(text, color = MaterialTheme.colorScheme.primary, style = MaterialTheme.typography.bodyMedium)
}

@Composable
private fun Message(line: ChatLine.Message, pictures: ChatPictures) {
    val message = line.message
    val quiet = MaterialTheme.colorScheme.onSurfaceVariant
    Column(Modifier.fillMaxWidth()) {
        line.answers?.let { Text("↪ @$it", color = quiet, style = MaterialTheme.typography.bodySmall) }
        if (line.removed) {
            Text("${message.displayName}: ${stringResource(R.string.chat_removed)}", color = quiet, fontStyle = FontStyle.Italic)
            return@Column
        }
        val background = MaterialTheme.colorScheme.surface
        val color = remember(message.color, background) { nameColor(message.color, background) } ?: quiet
        val pieces = remember(message, pictures) { message.pieces(pictures) }
        val text = remember(message, pieces, color) {
            buildAnnotatedString {
                withStyle(SpanStyle(color = color, fontWeight = FontWeight.Bold)) {
                    append(message.displayName.ifEmpty { message.login })
                }
                append(if (message.isAction) " " else ": ")
                withStyle(if (message.isAction) SpanStyle(color = color) else SpanStyle()) { append(pieces) }
            }
        }
        val emotes = remember(pieces) { pieces.filterIsInstance<Piece.Emote>().associate { it.id() to it.content() } }
        Text(text, inlineContent = emotes, style = MaterialTheme.typography.bodyMedium)
    }
}

private fun AnnotatedString.Builder.append(pieces: List<Piece>) {
    for (piece in pieces) {
        when (piece) {
            is Piece.Plain -> append(piece.text)
            is Piece.Emote -> appendInlineContent(piece.id(), piece.text)
        }
    }
}

private fun Piece.Emote.id() = pictures.joinToString(" ")

private fun Piece.Emote.content() = InlineTextContent(
    Placeholder(EMOTE_SIZE, EMOTE_SIZE, PlaceholderVerticalAlign.TextCenter),
) { name ->
    Box(Modifier.fillMaxSize()) {
        for ((index, picture) in pictures.withIndex()) {
            AsyncImage(picture, contentDescription = name.takeIf { index == 0 }, Modifier.fillMaxSize())
        }
    }
}

private val EMOTE_SIZE = 1.8.em

@Composable
private fun statusText(state: ChatState): String? = when (state.status) {
    ChatState.Status.LOADING -> stringResource(R.string.chat_loading)
    // Nothing ever came: turned off by the channel, or out of reach.
    ChatState.Status.WAITING if state.log == ChatLog() -> stringResource(R.string.chat_unavailable)
    ChatState.Status.WAITING -> stringResource(R.string.chat_waiting)
    ChatState.Status.GONE -> stringResource(R.string.chat_gone)
    ChatState.Status.READY -> null
}

/** The rules in force. */
@Composable
private fun roomTexts(room: RoomState): List<String> = listOfNotNull(
    room.slowSeconds?.takeIf { it > 0 }?.let { stringResource(R.string.chat_slow, it) },
    room.followersOnlyMinutes?.takeIf { it > 0 }?.let { stringResource(R.string.chat_followers) },
    stringResource(R.string.chat_subscribers).takeIf { room.subsOnly == true },
    stringResource(R.string.chat_emotes).takeIf { room.emoteOnly == true },
)
