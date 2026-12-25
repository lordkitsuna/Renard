package app.renard.data.api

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
    data class Twitch(val linkedLogin: String?)

    @Serializable
    data class Server(val version: String)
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
