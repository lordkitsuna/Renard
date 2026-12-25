package app.renard.ui.common

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import app.renard.R
import app.renard.data.Card
import app.renard.data.ChannelLink
import app.renard.data.LinkTarget
import app.renard.data.PlayTarget
import coil3.compose.AsyncImage

/** What tapping parts of a card does. */
data class CardActions(
    /** Opens the screen of what a card leads to, which plays it. */
    val play: (PlayTarget) -> Unit,
    val openChannel: (String) -> Unit,
    /** An address outside the app, in the browser. */
    val openWeb: (String) -> Unit,
    val openPlaylist: (String) -> Unit,
    val openLink: (LinkTarget) -> Unit,
)

/** A list entry, full width. */
@Composable
fun CardRow(card: Card, actions: CardActions) {
    when (card) {
        is Card.Video -> VideoCard(card, actions)
        is Card.Channel -> ChannelCard(card, actions)
        is Card.Playlist -> Tile(
            thumbnail = card.thumbnail,
            badge = card.videos?.let { stringResource(R.string.video_count, compact(it)) },
            title = card.title,
            details = listOfNotNull(card.owner),
            open = { actions.openPlaylist(card.id) },
        )
    }
}

/** A video with its picture above its title. */
@Composable
fun VideoCard(card: Card.Video, actions: CardActions, modifier: Modifier = Modifier) {
    Tile(
        thumbnail = card.thumbnail,
        badge = badge(card),
        title = card.title,
        details = details(card),
        open = { actions.play(card.target) },
        modifier = modifier,
        live = card.status == Card.Status.LIVE,
        channel = card.channel,
        openChannel = card.channel?.let { opening(it, actions) },
        watched = card.watched,
    )
}

/** What opens the channel's page; null if it has none. */
private fun opening(channel: ChannelLink, actions: CardActions): (() -> Unit)? = when {
    channel.id != null -> ({ actions.openChannel(channel.id) })
    channel.login != null -> ({ actions.play(PlayTarget.TwitchChannel(channel.login)) })
    else -> null
}

@Composable
private fun badge(card: Card.Video): String? = when (card.status) {
    Card.Status.LIVE -> stringResource(R.string.live)
    Card.Status.UPCOMING -> stringResource(R.string.upcoming)
    Card.Status.SHORT -> stringResource(R.string.short_video)
    Card.Status.VIDEO -> card.duration?.let(android.text.format.DateUtils::formatElapsedTime)
}

@Composable
private fun details(card: Card.Video): List<String> = buildList {
    card.channel?.let { add(it.name) }
    if (card.status == Card.Status.LIVE) {
        card.viewers?.let { add(stringResource(R.string.viewers, compact(it))) }
    } else {
        card.views?.let { add(stringResource(R.string.views, compact(it))) }
        (card.time?.let(::relativeTime) ?: card.timeText)?.let { add(it) }
    }
    if (card.membersOnly) add(stringResource(R.string.members_only))
}

@Composable
private fun Tile(
    thumbnail: String?,
    badge: String?,
    title: String,
    details: List<String>,
    open: () -> Unit,
    modifier: Modifier = Modifier,
    live: Boolean = false,
    channel: ChannelLink? = null,
    openChannel: (() -> Unit)? = null,
    watched: Float? = null,
) {
    Column(
        modifier = modifier.fillMaxWidth().clip(MaterialTheme.shapes.medium).clickable(onClick = open),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Box(
            Modifier
                .fillMaxWidth()
                .aspectRatio(16f / 9f)
                .clip(MaterialTheme.shapes.medium)
                .background(MaterialTheme.colorScheme.surfaceContainer),
        ) {
            AsyncImage(thumbnail, contentDescription = null, Modifier.matchParentSize(), contentScale = ContentScale.Crop)
            if (badge != null) Badge(badge, live, Modifier.align(Alignment.BottomEnd).padding(8.dp))
            if (watched != null) {
                LinearProgressIndicator(progress = { watched }, Modifier.align(Alignment.BottomCenter).fillMaxWidth())
            }
        }
        Row(Modifier.padding(horizontal = 4.dp), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            if (channel?.avatar != null) {
                val tap = if (openChannel == null) Modifier else Modifier.clickable(onClickLabel = channel.name, onClick = openChannel)
                Avatar(channel.avatar, 36.dp, tap)
            }
            Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Text(title, maxLines = 2, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.titleSmall)
                Text(
                    details.joinToString(" · "),
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
    }
}

@Composable
private fun Badge(text: String, live: Boolean, modifier: Modifier) {
    // The colours of the web UI's badges, the same on every picture.
    val background = if (live) Color(0xFFC0392B) else Color(0xCC120E0B)
    Text(
        text,
        modifier.clip(MaterialTheme.shapes.small).background(background).padding(horizontal = 6.dp, vertical = 2.dp),
        color = Color.White,
        style = MaterialTheme.typography.labelMedium,
    )
}

@Composable
private fun ChannelCard(card: Card.Channel, actions: CardActions) {
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .clip(MaterialTheme.shapes.medium)
            .clickable { card.link.id?.let(actions.openChannel) }
            .padding(4.dp),
        horizontalArrangement = Arrangement.spacedBy(16.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Avatar(card.link.avatar, 64.dp)
        Column {
            Text(card.link.name, style = MaterialTheme.typography.titleMedium)
            card.subscribers?.let {
                Text(
                    stringResource(R.string.subscribers, compact(it)),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
    }
}

/** A channel's round picture. */
@Composable
fun Avatar(url: String?, size: Dp, modifier: Modifier = Modifier) {
    AsyncImage(
        model = url,
        contentDescription = null,
        modifier = Modifier
            .size(size)
            .clip(CircleShape)
            .background(MaterialTheme.colorScheme.surfaceContainerHigh)
            .then(modifier),
        contentScale = ContentScale.Crop,
    )
}

/** The width of a card in a row that scrolls sideways. */
val SideCard: Modifier = Modifier.width(260.dp)
