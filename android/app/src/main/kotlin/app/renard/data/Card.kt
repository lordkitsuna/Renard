package app.renard.data

import app.renard.data.api.ContentItem
import app.renard.data.api.FeedItem
import app.renard.data.api.HistoryItem
import app.renard.data.api.LiveEntry
import app.renard.data.api.OwnPlaylist
import okhttp3.HttpUrl
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull

/** One entry of a list, whichever service and route it came from. */
sealed interface Card {
    /** Unique within a list. */
    val key: String

    /** A video, a broadcast or a live channel. */
    data class Video(
        override val key: String,
        val title: String,
        val thumbnail: String?,
        val channel: ChannelLink?,
        val status: Status,
        /** Seconds; null if unknown. */
        val duration: Long?,
        val views: Long?,
        val viewers: Long?,
        /** Unix milliseconds: the upload, or the planned start. */
        val time: Long?,
        /** The time as the server words it, where [time] is unknown. */
        val timeText: String?,
        val membersOnly: Boolean,
        val target: PlayTarget,
        /** How much of it the user watched, from 0 to 1; null if unknown. */
        val watched: Float? = null,
    ) : Card {
        /** The id if it is a YouTube video. */
        val youTubeId: String?
            get() = (target as? PlayTarget.YouTube)?.id
    }

    data class Channel(
        override val key: String,
        val link: ChannelLink,
        val subscribers: Long?,
    ) : Card

    data class Playlist(
        override val key: String,
        val title: String,
        val thumbnail: String?,
        val owner: String?,
        val videos: Long?,
        val id: String,
    ) : Card

    enum class Status { VIDEO, SHORT, LIVE, UPCOMING }
}

/** A channel's name and picture; one of [id] and [login] leads to its page. */
data class ChannelLink(
    /** Of a YouTube channel. */
    val id: String?,
    val name: String,
    val avatar: String?,
    /** Of a Twitch channel. */
    val login: String? = null,
)

fun FeedItem.toCard(): Card.Video {
    val youTube = service == "youtube"
    val status = when {
        kind == "live" -> Card.Status.LIVE
        kind == "upcoming" -> Card.Status.UPCOMING
        isShort -> Card.Status.SHORT
        else -> Card.Status.VIDEO
    }
    return Card.Video(
        key = "$service:$channelId:$id",
        title = title.orEmpty(),
        thumbnail = thumbnail,
        channel = uploaderName?.let { ChannelLink(channelId.takeIf { youTube }, it, uploaderAvatar, login) },
        status = status,
        duration = duration.takeIf { it > 0 },
        views = views.takeIf { it >= 0 },
        viewers = viewers,
        time = scheduledStartMs ?: uploaded.takeIf { it > 0 },
        timeText = null,
        membersOnly = membersOnly == true,
        target = when {
            youTube -> PlayTarget.YouTube(id)
            status != Card.Status.LIVE && vodId != null -> PlayTarget.TwitchBroadcast(vodId)
            else -> PlayTarget.TwitchChannel(login ?: channelId)
        },
    )
}

fun LiveEntry.toCard(): Card.Video {
    val youTube = service == "youtube"
    return Card.Video(
        key = "$service:$id:$itemId",
        title = title.orEmpty(),
        thumbnail = thumbnail,
        channel = ChannelLink(id.takeIf { youTube }, name ?: login ?: id, avatar, login.takeUnless { youTube }),
        status = Card.Status.LIVE,
        duration = null,
        views = null,
        viewers = viewers,
        time = null,
        timeText = null,
        membersOnly = false,
        target = if (youTube) PlayTarget.YouTube(itemId) else PlayTarget.TwitchChannel(login ?: id),
    )
}

/** The card of a search or channel entry; null if it leads nowhere. */
fun ContentItem.toCard(): Card? {
    val target = url ?: return null
    return when (type) {
        "channel" -> {
            val id = channelId(target) ?: return null
            Card.Channel(target, ChannelLink(id, name.orEmpty(), thumbnail), subscribers.takeIf { it >= 0 })
        }
        "playlist" -> {
            val id = query(target, "list") ?: return null
            Card.Playlist(target, name.orEmpty(), thumbnail, uploaderName, videos.takeIf { it >= 0 }, id)
        }
        "stream" -> {
            val id = query(target, "v") ?: return null
            Card.Video(
                key = target,
                title = title.orEmpty(),
                thumbnail = thumbnail,
                channel = uploaderName?.let { ChannelLink(uploaderUrl?.let(::channelId), it, uploaderAvatar) },
                status = if (isShort) Card.Status.SHORT else Card.Status.VIDEO,
                duration = duration.takeIf { it > 0 },
                views = views.takeIf { it >= 0 },
                viewers = null,
                time = uploaded.takeIf { it > 0 },
                timeText = uploadedDate,
                membersOnly = false,
                target = PlayTarget.YouTube(id),
            )
        }
        else -> null
    }
}

fun HistoryItem.toCard() = Card.Video(
    key = id,
    title = title ?: id,
    thumbnail = thumbnail,
    channel = uploaderName?.let { ChannelLink(null, it, null) },
    status = Card.Status.VIDEO,
    duration = duration.takeIf { it > 0 },
    views = null,
    viewers = null,
    time = watchedAt,
    timeText = null,
    membersOnly = false,
    target = PlayTarget.YouTube(id),
    watched = if (duration > 0) (position.toFloat() / duration).coerceIn(0f, 1f) else null,
)

fun OwnPlaylist.toCard() = Card.Playlist(id, name, thumbnail, owner = null, videos.takeIf { it >= 0 }, id)

// Piped's list entries carry paths such as `/watch?v=...`.
private fun parse(path: String): HttpUrl? = "https://renard.invalid$path".toHttpUrlOrNull()

private fun query(path: String, name: String): String? = parse(path)?.queryParameter(name)

private fun channelId(path: String): String? =
    parse(path)?.pathSegments?.takeIf { it.size == 2 && it[0] == "channel" }?.get(1)
