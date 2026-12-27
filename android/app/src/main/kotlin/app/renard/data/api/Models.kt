package app.renard.data.api

import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable

// The bodies of docs/openapi.json that the app uses. ContractTest checks
// that the server promises every field that is required here.

@Serializable
data class SignInRequest(val username: String, val password: String, val deviceName: String)

@Serializable
data class SignedIn(val token: String, val session: DeviceSession)

@Serializable
data class DeviceSession(val id: String, val deviceName: String?)

@Serializable
data class Me(val account: Account, val youtube: YouTube, val twitch: Twitch, val server: Server) {
    @Serializable
    data class Account(val name: String, val isAdmin: Boolean)

    /** [state] is `unavailable`, `none`, `saved`, `kept` or `expired`. */
    @Serializable
    data class YouTube(val state: String)

    @Serializable
    data class Twitch(val linkedLogin: String?, val adFreeLogin: String?)

    @Serializable
    data class Server(val version: String, val features: Features)

    /** What this server offers. */
    @Serializable
    data class Features(val twitchChatSend: Boolean, val twitchAdFree: Boolean)
}

/** The error body of the `/x/` routes; every field may be missing. */
@Serializable
data class ErrorBody(val message: String? = null, val code: String? = null)

/** One entry of the feed; see the contract for the meaning of [kind]. */
@Serializable
data class FeedItem(
    val service: String,
    val channelId: String,
    val id: String,
    val kind: String,
    val title: String? = null,
    val thumbnail: String? = null,
    val uploaderName: String? = null,
    val uploaderAvatar: String? = null,
    val duration: Long = -1,
    val views: Long = -1,
    val uploaded: Long = -1,
    val scheduledStartMs: Long? = null,
    val viewers: Long? = null,
    val login: String? = null,
    val vodId: String? = null,
    val membersOnly: Boolean? = null,
    val isShort: Boolean = false,
)

@Serializable
data class FeedPage(val items: List<FeedItem>, val nextBefore: String?)

@Serializable
data class LiveEntry(
    val service: String,
    val id: String,
    val itemId: String,
    val login: String? = null,
    val name: String? = null,
    val title: String? = null,
    val viewers: Long? = null,
    val thumbnail: String? = null,
    val avatar: String? = null,
)

@Serializable
data class LiveNow(val items: List<LiveEntry>)

/** What the watch screen shows and plays. Counts are -1 when unknown. */
@Serializable
data class Watch(
    val id: String,
    val kind: String,
    val title: String?,
    val description: String?,
    val thumbnail: String?,
    val channel: Channel,
    val duration: Long,
    val views: Long,
    val likes: Long,
    /** Unix milliseconds; the planned start of an upcoming video. */
    val uploaded: Long,
    val media: Media?,
    val chapters: List<Chapter>,
    val subtitles: List<Subtitle>,
    /** Seconds. */
    val position: Long?,
    /** The video autoplay goes on with. */
    val upNext: String?,
    val related: List<ContentItem>,
    val segments: List<Segment>?,
    val chat: Chat?,
) {
    @Serializable
    data class Channel(val id: String?, val name: String?, val avatar: String?, val subscribers: Long)

    /** [type] is `dash` or `hls`. */
    @Serializable
    data class Media(val type: String, val url: String, val fallbackUrl: String?)

    /** [type] is `live` or `replay`. */
    @Serializable
    data class Chat(val type: String)

    @Serializable
    data class Chapter(val title: String?, val start: Long)

    @Serializable
    data class Subtitle(
        val url: String? = null,
        val mimeType: String? = null,
        val name: String? = null,
        val code: String? = null,
    )

    /** SponsorBlock's own shape: [segment] is start and end in seconds. */
    @Serializable
    data class Segment(
        val segment: List<Double> = emptyList(),
        val category: String = "",
        val actionType: String = "",
    )
}

/** Watch progress and when it was made. */
@Serializable
data class ProgressReport(val entries: List<Entry>) {
    /** Seconds; [watchedAt] is Unix milliseconds. */
    @Serializable
    data class Entry(
        val videoId: String,
        val position: Long,
        val duration: Long?,
        val watchedAt: Long,
        /** `twitch` for a past broadcast. */
        val service: String = "youtube",
    )
}

/** The user's preferences, shared with the web UI; see the contract. */
@Serializable
data class Prefs(
    /** The highest video height to pick; null is automatic. */
    val quality: Int? = null,
    /** The language of the captions to show; null shows none. */
    val subtitles: String? = null,
    val autoplayNext: Boolean = false,
    /** `system`, `dark` or `light`. */
    val theme: String = "system",
    val feedHideWatched: Boolean = false,
)

@Serializable
data class Transcript(val track: Track, val tracks: List<Track>, val cues: List<Cue>) {
    @Serializable
    data class Track(val code: String, val name: String, val autoGenerated: Boolean)

    @Serializable
    data class Cue(val startMs: Long, val text: String)
}

/** A video the user watched; [position] is in seconds, [watchedAt] Unix ms. */
@Serializable
data class HistoryItem(
    val id: String,
    val title: String? = null,
    val thumbnail: String? = null,
    val uploaderName: String? = null,
    val duration: Long = -1,
    val position: Long,
    val watchedAt: Long,
)

/** [nextBefore] leads to the next page. */
@Serializable
data class HistoryPage(val items: List<HistoryItem>, val nextBefore: Long? = null)

/** Whether the server records what the user watches. */
@Serializable
data class HistorySettings(val enabled: Boolean)

@Serializable
data class PlaylistPref(val playlistId: String, val rememberPositions: Boolean)

/** The saved YouTube cookies; times are Unix milliseconds. */
@Serializable
data class CookieStatus(
    val stored: Boolean,
    val updatedAt: Long?,
    val lastTestAt: Long?,
    /** `working`, `bot_check`, `expired` or `invalid`. */
    val lastTestResult: String?,
)

@Serializable
data class CookieText(val cookies: String)

// The bodies below are Piped's shapes: not in the contract, and lenient.

@Serializable
data class GroupEntry(val group: Group) {
    @Serializable
    data class Group(val id: String, val title: String)
}

/** A video, channel or playlist in a list, told apart by [type]. */
@Serializable
data class ContentItem(
    val type: String = "stream",
    val url: String? = null,
    val title: String? = null,
    val name: String? = null,
    val thumbnail: String? = null,
    val uploaderName: String? = null,
    val uploaderUrl: String? = null,
    val uploaderAvatar: String? = null,
    val duration: Long = -1,
    val views: Long = -1,
    val uploaded: Long = -1,
    val uploadedDate: String? = null,
    val isShort: Boolean = false,
    val subscribers: Long = -1,
    val videos: Long = -1,
)

@Serializable
data class SearchPage(val items: List<ContentItem> = emptyList(), val nextpage: String? = null)

@Serializable
data class ChannelPage(
    val id: String? = null,
    val name: String? = null,
    val avatarUrl: String? = null,
    val subscriberCount: Long = -1,
    val relatedStreams: List<ContentItem> = emptyList(),
    val nextpage: String? = null,
    val tabs: List<Tab> = emptyList(),
) {
    /** Another list of the channel; [data] is what the server wants back. */
    @Serializable
    data class Tab(val name: String, val data: String)
}

@Serializable
data class ChannelStreams(val relatedStreams: List<ContentItem> = emptyList(), val nextpage: String? = null)

@Serializable
data class ChannelTabPage(val content: List<ContentItem> = emptyList(), val nextpage: String? = null)

@Serializable
data class Subscribed(val subscribed: Boolean)

@Serializable
data class ChannelRef(val channelId: String)

/** [commentText] is HTML; [repliesPage] leads to the answers. */
@Serializable
data class Comment(
    val commentId: String = "",
    val author: String = "",
    val thumbnail: String? = null,
    val commentText: String? = null,
    val commentedTime: String = "",
    val repliesPage: String? = null,
    val likeCount: Long = -1,
    val replyCount: Long = -1,
    val pinned: Boolean = false,
)

@Serializable
data class CommentsPage(
    val comments: List<Comment> = emptyList(),
    val nextpage: String? = null,
    val disabled: Boolean = false,
)

/** One of the user's playlists. */
@Serializable
data class OwnPlaylist(val id: String, val name: String = "", val thumbnail: String? = null, val videos: Long = -1)

/** A playlist and its first videos: the server's own, or YouTube's. */
@Serializable
data class PlaylistPage(
    val name: String? = null,
    val uploader: String? = null,
    val videos: Long = -1,
    val relatedStreams: List<ContentItem> = emptyList(),
    val nextpage: String? = null,
)

/** Where a clip is from. */
@Serializable
data class ClippedVideo(val videoId: String)

/** What the player does with a video; [from] is where a seek began. Seconds. */
@Serializable
data class WatchReport(val videoId: String, val event: Event, val position: Double, val from: Double? = null) {
    @Serializable
    enum class Event {
        @SerialName("play")
        PLAY,

        @SerialName("pause")
        PAUSE,

        @SerialName("seek")
        SEEK,

        @SerialName("tick")
        TICK,

        @SerialName("end")
        END,
    }
}

/** How long YouTube still holds a video back, and whether for an ad break. */
@Serializable
data class HoldState(val holdMs: Long, val adBreak: Boolean)
