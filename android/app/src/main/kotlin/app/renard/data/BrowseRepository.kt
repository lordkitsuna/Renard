package app.renard.data

import app.renard.data.api.ChannelPage
import app.renard.data.api.ContentItem

/** Some cards and the token of the page after them, null on the last. */
data class Page(val cards: List<Card>, val next: String?)

/** Searching, and looking at channels. */
class BrowseRepository(private val accounts: AccountRepository) {
    /** [filter] is one of the server's: `all`, `videos`, `channels`, `playlists`. */
    suspend fun search(session: StoredSession, query: String, filter: String, next: String?): Page =
        accounts.call(session) { search(it, query, filter, next) }.let { page(it.items, it.nextpage) }

    suspend fun suggestions(session: StoredSession, query: String): List<String> =
        accounts.call(session) { suggestions(it, query) }

    suspend fun channel(session: StoredSession, id: String): ChannelPage = accounts.call(session) { channel(it, id) }

    /** The id of the channel a link names. */
    suspend fun channelId(session: StoredSession, link: LinkTarget.NamedChannel): String? =
        accounts.call(session) { namedChannel(it, link.path) }.id

    /** The id of the video a clip is from. */
    suspend fun clippedVideo(session: StoredSession, clip: String): String =
        accounts.call(session) { clip(it, clip) }.videoId

    /** More of the channel's videos, after the ones [channel] returned. */
    suspend fun moreOfChannel(session: StoredSession, id: String, next: String): Page =
        accounts.call(session) { moreOfChannel(it, id, next) }.let { page(it.relatedStreams, it.nextpage) }

    /** A page of another tab of a channel; [data] is the tab's own. */
    suspend fun tab(session: StoredSession, data: String, next: String?): Page =
        accounts.call(session) { channelTab(it, data, next) }.let { page(it.content, it.nextpage) }

    suspend fun isSubscribed(session: StoredSession, channel: String): Boolean =
        accounts.call(session) { isSubscribed(it, channel) }

    suspend fun setSubscribed(session: StoredSession, channel: String, subscribed: Boolean) =
        accounts.call(session) { setSubscribed(it, channel, subscribed) }
}

/** The first page of the channel's videos. */
fun ChannelPage.videos(): Page = page(relatedStreams, nextpage)

// Piped's last page has no token, or an empty one.
internal fun page(items: List<ContentItem>, next: String?) =
    Page(items.mapNotNull { it.toCard() }, next?.takeIf { it.isNotEmpty() })
