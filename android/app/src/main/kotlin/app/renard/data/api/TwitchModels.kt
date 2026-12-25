package app.renard.data.api

import kotlinx.serialization.Serializable

/** A channel that is live now; [startedMs] is Unix milliseconds. */
@Serializable
data class TwitchStream(
    val id: String,
    val login: String,
    val name: String?,
    val title: String?,
    val game: String?,
    val viewers: Long?,
    val startedMs: Long?,
    val playlistUrl: String,
)

/** A past broadcast; times are Unix milliseconds. */
@Serializable
data class TwitchVideo(
    val title: String?,
    /** The channel's login. */
    val channel: String,
    val lengthSeconds: Long?,
    val createdAt: Long?,
    /** When Twitch is expected to delete it. */
    val expiresAt: Long?,
    /** Not empty if parts have no sound. */
    val mutedSegments: List<Muted>,
    val hls: String,
) {
    @Serializable
    data class Muted(val startSeconds: Long)
}

@Serializable
data class BroadcastPage(val items: List<Item>, val nextCursor: String? = null) {
    @Serializable
    data class Item(
        val id: String,
        val title: String? = null,
        val createdAt: Long? = null,
        val lengthSeconds: Long? = null,
        val viewCount: Long? = null,
        val thumbnails: List<Thumbnail>,
    )

    @Serializable
    data class Thumbnail(val url: String, val width: Long)
}

/** Seconds; null if the user never watched it. */
@Serializable
data class BroadcastPosition(val position: Long?)

/** A channel the user follows; [handle] is a Twitch channel's login. */
@Serializable
data class FollowedChannel(
    val service: String,
    val id: String,
    val name: String? = null,
    val handle: String? = null,
    val avatar: String? = null,
)

@Serializable
data class FollowRequest(val logins: List<String>)

/** [notFound] has the logins that Twitch does not know. */
@Serializable
data class FollowResult(val notFound: List<String>)

/** Whose token is stored for ad-free viewing, and since when (Unix ms). */
@Serializable
data class TwitchSessionStatus(val login: String?, val savedAt: Long?)

@Serializable
data class TwitchToken(val token: String)

/** The code to enter at Twitch; times are seconds. */
@Serializable
data class LinkStart(
    val linkId: String,
    val userCode: String,
    val verificationUri: String,
    val expiresIn: Long,
    val interval: Long,
)

/** [status] is `pending`, `slow_down`, `linked`, `expired` or `failed`. */
@Serializable
data class LinkState(val status: String, val interval: Long)
