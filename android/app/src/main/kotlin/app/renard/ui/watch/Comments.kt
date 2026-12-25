package app.renard.ui.watch

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import app.renard.R
import app.renard.data.LinkTarget
import app.renard.data.api.ApiException
import app.renard.data.api.Comment
import app.renard.data.api.CommentsPage
import app.renard.ui.ErrorText
import app.renard.ui.Problem
import app.renard.ui.common.Avatar
import app.renard.ui.common.RichText
import app.renard.ui.common.compact
import app.renard.ui.toErrorText
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

/** One line of the comment list. */
sealed interface CommentRow {
    val key: String

    /** [reply] is an answer to the comment above it. */
    data class Entry(val comment: Comment, val reply: Boolean) : CommentRow {
        override val key get() = comment.commentId
    }

    /** Loads the [page] of replies in its place. */
    data class Replies(val page: String, val count: Long) : CommentRow {
        override val key get() = "replies:$page"
    }
}

data class CommentsState(
    val rows: List<CommentRow> = emptyList(),
    /** The next page of comments; null before the first and after the last. */
    val next: String? = null,
    val started: Boolean = false,
    val loading: Boolean = false,
    val disabled: Boolean = false,
    val error: ErrorText? = null,
)

/** The comments of a video, loaded once they are looked at. */
class Comments(private val scope: CoroutineScope, private val load: suspend (page: String?) -> CommentsPage) {
    private val mutableState = MutableStateFlow(CommentsState())
    val state: StateFlow<CommentsState> = mutableState.asStateFlow()

    /** Loads the first page, or the one after what is there. */
    fun more() {
        val before = mutableState.value
        if (before.loading || (before.started && before.next == null)) return
        fetch(before.next) { page ->
            copy(rows = rows + rows(page, reply = false), next = page.nextpage, started = true, disabled = page.disabled)
        }
    }

    fun open(replies: CommentRow.Replies) {
        if (mutableState.value.loading) return
        fetch(replies.page) { page ->
            val more = page.nextpage?.let { CommentRow.Replies(it, count = -1) }
            copy(rows = rows.flatMap { if (it == replies) rows(page, reply = true) + listOfNotNull(more) else listOf(it) })
        }
    }

    private fun fetch(page: String?, add: CommentsState.(CommentsPage) -> CommentsState) {
        mutableState.update { it.copy(loading = true, error = null) }
        scope.launch {
            try {
                val loaded = load(page)
                mutableState.update { state ->
                    val added = state.add(loaded)
                    // YouTube repeats comments between pages.
                    added.copy(rows = added.rows.distinctBy(CommentRow::key), loading = false)
                }
            } catch (error: ApiException) {
                mutableState.update { it.copy(loading = false, error = error.toErrorText()) }
            }
        }
    }

    private fun rows(page: CommentsPage, reply: Boolean): List<CommentRow> = page.comments.flatMap { comment ->
        val replies = comment.repliesPage?.let { CommentRow.Replies(it, comment.replyCount) }
        listOfNotNull(CommentRow.Entry(comment, reply), replies)
    }
}

/** The comments as items of the watch screen's list. */
fun LazyListScope.comments(comments: Comments, state: CommentsState, videoId: String, open: (LinkTarget) -> Unit) {
    items(state.rows, key = { it.key }) { row ->
        when (row) {
            is CommentRow.Entry -> CommentEntry(row, videoId, open)
            is CommentRow.Replies -> TextButton(onClick = { comments.open(row) }, Modifier.padding(start = 40.dp)) {
                val count = row.count.toInt()
                Text(
                    if (count > 0) pluralStringResource(R.plurals.replies, count, count) else stringResource(R.string.more_replies),
                )
            }
        }
    }
    item(key = "comments end") {
        // On screen means the list was scrolled this far.
        if (state.error == null) LaunchedEffect(state.next, state.started) { comments.more() }
        when {
            state.error != null -> Column {
                Problem(state.error, retry = comments::more)
                Button(onClick = comments::more) { Text(stringResource(R.string.retry)) }
            }
            state.loading -> CircularProgressIndicator()
            state.disabled -> Text(stringResource(R.string.comments_off))
            state.started && state.rows.isEmpty() -> Text(stringResource(R.string.comments_none))
        }
    }
}

@Composable
private fun CommentEntry(row: CommentRow.Entry, videoId: String, open: (LinkTarget) -> Unit) {
    val comment = row.comment
    Row(
        Modifier.fillMaxWidth().padding(start = if (row.reply) 40.dp else 0.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Avatar(comment.thumbnail, if (row.reply) 24.dp else 32.dp)
        Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
            val facts = listOfNotNull(
                comment.author,
                comment.commentedTime.takeIf(String::isNotEmpty),
                if (comment.pinned) stringResource(R.string.pinned) else null,
            )
            Text(
                facts.joinToString(" · "),
                style = MaterialTheme.typography.labelMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            RichText(comment.commentText.orEmpty(), videoId, open)
            if (comment.likeCount > 0) {
                Text(
                    stringResource(R.string.likes, compact(comment.likeCount)),
                    style = MaterialTheme.typography.labelSmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
    }
}
