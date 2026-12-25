package app.renard.data

import app.renard.data.api.FeedItem
import app.renard.data.api.FeedPage
import app.renard.data.api.GroupEntry
import app.renard.data.api.RenardApi
import app.renard.data.cache.FeedDao
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.map

/** What part of the feed to show. */
data class FeedFilter(val group: String? = null, val hideWatched: Boolean = false) {
    internal val key: String get() = "${group.orEmpty()}|$hideWatched"
}

/** The subscription feed: read from the cache, filled from the server. */
class FeedRepository(private val accounts: AccountRepository, private val cache: FeedDao) {
    fun observe(filter: FeedFilter): Flow<List<Card.Video>> = cache.observe(filter.key).map { rows ->
        // The same video can move onto a later page while paging.
        rows.map { json.decodeFromString(FeedItem.serializer(), it).toCard() }.distinctBy { it.key }
    }

    /** Loads the newest page, which replaces what was cached. */
    suspend fun refresh(session: StoredSession, filter: FeedFilter) {
        val page = load(session, filter, before = null)
        cache.replace(filter.key, page.encoded(), page.nextBefore)
    }

    /** Loads the page after the cached ones; false if there is none. */
    suspend fun more(session: StoredSession, filter: FeedFilter): Boolean {
        val before = cache.end(filter.key)?.nextBefore ?: return false
        val page = load(session, filter, before)
        cache.append(filter.key, before, page.encoded(), page.nextBefore)
        return true
    }

    /** The followed channels that are live, busiest first. */
    suspend fun live(session: StoredSession): List<Card.Video> =
        accounts.call(session) { live(it) }.items.map { it.toCard() }.distinctBy { it.key }

    suspend fun groups(session: StoredSession): List<GroupEntry.Group> =
        accounts.call(session) { groups(it) }.map { it.group }

    private suspend fun load(session: StoredSession, filter: FeedFilter, before: String?): FeedPage =
        accounts.call(session) { feed(it, filter.group, filter.hideWatched, before) }

    private fun FeedPage.encoded() = items.map { json.encodeToString(FeedItem.serializer(), it) }

    private companion object {
        val json = RenardApi.json
    }
}
