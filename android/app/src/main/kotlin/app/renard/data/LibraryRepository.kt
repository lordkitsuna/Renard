package app.renard.data

import app.renard.data.api.CookieStatus
import app.renard.data.api.CookieText
import app.renard.data.api.HistorySettings
import app.renard.data.api.OwnPlaylist
import app.renard.data.api.PlaylistPage
import app.renard.data.api.PlaylistPref
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive

/** A playlist as the player goes through it. */
data class Queue(
    val list: String,
    val name: String,
    /** Each video once, so that playing on always ends. */
    val videos: List<Card.Video>,
    /** Leads to the videos after these; null if there are none. */
    val next: String?,
    /** Whether to resume its videos and record progress in them. */
    val remember: Boolean,
) {
    /** The id of the video after [current]; null if it is last or not here. */
    fun after(current: String): String? {
        val index = videos.indexOfFirst { it.youTubeId == current }
        return if (index < 0) null else videos.getOrNull(index + 1)?.youTubeId
    }
}

/** What the user keeps on the server: history, playlists, YouTube cookies. */
class LibraryRepository(private val accounts: AccountRepository) {
    suspend fun history(session: StoredSession, before: String?): Page =
        accounts.call(session) { history(it, before) }.let { page ->
            Page(page.items.map { it.toCard() }, page.nextBefore?.toString())
        }

    suspend fun forgetWatch(session: StoredSession, videoId: String) =
        accounts.call(session) { forgetWatch(it, videoId) }

    suspend fun clearHistory(session: StoredSession) = accounts.call(session) { clearHistory(it) }

    suspend fun recordsHistory(session: StoredSession): Boolean = accounts.call(session) { historySettings(it) }.enabled

    suspend fun setRecordsHistory(session: StoredSession, enabled: Boolean): Boolean =
        accounts.call(session) { setHistorySettings(it, HistorySettings(enabled)) }.enabled

    suspend fun ownPlaylists(session: StoredSession): List<OwnPlaylist> = accounts.call(session) { ownPlaylists(it) }

    suspend fun createPlaylist(session: StoredSession, name: String) =
        change(session, "create", "name" to JsonPrimitive(name))

    suspend fun renamePlaylist(session: StoredSession, id: String, name: String) =
        change(session, "rename", "playlistId" to JsonPrimitive(id), "name" to JsonPrimitive(name))

    suspend fun deletePlaylist(session: StoredSession, id: String) =
        change(session, "delete", "playlistId" to JsonPrimitive(id))

    suspend fun addToPlaylist(session: StoredSession, id: String, videoId: String) =
        change(session, "add", "playlistId" to JsonPrimitive(id), "videoId" to JsonPrimitive(videoId))

    /** Removes the video at [index], counted from 0. */
    suspend fun removeFromPlaylist(session: StoredSession, id: String, index: Int) =
        change(session, "remove", "playlistId" to JsonPrimitive(id), "index" to JsonPrimitive(index))

    private suspend fun change(session: StoredSession, change: String, vararg fields: Pair<String, JsonPrimitive>) =
        accounts.call(session) { changePlaylists(it, change, JsonObject(mapOf(*fields))) }

    suspend fun playlist(session: StoredSession, id: String): PlaylistPage = accounts.call(session) { playlist(it, id) }

    /** More of the playlist's videos, after the ones [playlist] returned. */
    suspend fun moreOfPlaylist(session: StoredSession, id: String, next: String): Page =
        accounts.call(session) { moreOfPlaylist(it, id, next) }.let { page(it.relatedStreams, it.nextpage) }

    suspend fun remembersPositions(session: StoredSession, list: String): Boolean =
        accounts.call(session) { playlistPrefs(it) }.find { it.playlistId == list }?.rememberPositions ?: true

    suspend fun setRemembersPositions(session: StoredSession, list: String, remember: Boolean) =
        accounts.call(session) { setPlaylistPref(it, PlaylistPref(list, remember)) }

    /** The playlist [list] as a queue that reaches past [current]. */
    suspend fun queue(session: StoredSession, list: String, current: String): Queue {
        val remember = remembersPositions(session, list)
        val first = playlist(session, list)
        val page = first.videos()
        val queue = Queue(list, first.name.orEmpty(), emptyList(), page.next, remember)
        return extend(session, queue.with(page), current)
    }

    /** Loads more of [queue] until it has a video after [current], if any. */
    suspend fun extend(session: StoredSession, queue: Queue, current: String): Queue {
        var extended = queue
        repeat(MAX_PAGES) {
            val next = extended.next
            if (next == null || extended.after(current) != null) return extended
            extended = extended.with(moreOfPlaylist(session, queue.list, next))
        }
        return extended
    }

    private fun Queue.with(page: Page) = copy(
        videos = (videos + page.cards.filterIsInstance<Card.Video>()).distinctBy { it.youTubeId },
        next = page.next,
    )

    suspend fun cookies(session: StoredSession): CookieStatus = accounts.call(session) { cookies(it) }

    suspend fun saveCookies(session: StoredSession, text: String): CookieStatus =
        accounts.call(session) { saveCookies(it, CookieText(text)) }

    /** Tries the saved cookies at YouTube. */
    suspend fun testCookies(session: StoredSession): CookieStatus = accounts.call(session) {
        testCookies(it)
        cookies(it)
    }

    suspend fun removeCookies(session: StoredSession): CookieStatus = accounts.call(session) {
        removeCookies(it)
        cookies(it)
    }

    private companion object {
        /** Pages of 100: enough for the longest playlists. */
        const val MAX_PAGES = 50
    }
}

/** The first page of the playlist's videos. */
fun PlaylistPage.videos(): Page = page(relatedStreams, nextpage)
