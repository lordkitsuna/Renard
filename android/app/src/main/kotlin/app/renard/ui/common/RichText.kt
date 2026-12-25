package app.renard.ui.common

import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.LinkAnnotation
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextLinkStyles
import androidx.compose.ui.text.fromHtml
import androidx.compose.ui.text.style.TextOverflow
import app.renard.data.LinkTarget
import app.renard.data.linkTarget
import app.renard.data.timesIn

/** The server's HTML below the video [videoId]: links and times lead on. */
@Composable
fun RichText(
    html: String,
    videoId: String,
    open: (LinkTarget) -> Unit,
    modifier: Modifier = Modifier,
    maxLines: Int = Int.MAX_VALUE,
) {
    val color = MaterialTheme.colorScheme.primary
    val latest by rememberUpdatedState(open)
    val text = remember(html, videoId, color) {
        linked(html, videoId, TextLinkStyles(SpanStyle(color = color))) { latest(it) }
    }
    Text(text, modifier, maxLines = maxLines, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.bodyMedium)
}

private fun linked(
    html: String,
    videoId: String,
    styles: TextLinkStyles,
    open: (LinkTarget) -> Unit,
): AnnotatedString {
    val parsed = AnnotatedString.fromHtml(html, styles) { link ->
        (link as? LinkAnnotation.Url)?.let { linkTarget(it.url, videoId) }?.let(open)
    }
    val links = parsed.getLinkAnnotations(0, parsed.length)
    return AnnotatedString.Builder(parsed).apply {
        for ((range, seconds) in timesIn(parsed.text)) {
            if (links.any { it.start <= range.last && range.first < it.end }) continue
            val moment = LinkAnnotation.Clickable("time", styles) { open(LinkTarget.Moment(seconds)) }
            addLink(moment, range.first, range.last + 1)
        }
    }.toAnnotatedString()
}
