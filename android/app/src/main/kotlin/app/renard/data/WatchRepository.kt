package app.renard.data

import app.renard.data.api.ApiException
import app.renard.data.api.CommentsPage
import app.renard.data.api.ProgressReport
import app.renard.data.api.Transcript
import app.renard.data.api.Watch
import app.renard.data.cache.ProgressDao
import app.renard.data.cache.ProgressRow
import app.renard.player.Program
import kotlinx.coroutines.async
import kotlinx.coroutines.coroutineScope

/** Videos to watch, and how far they were watched. */
class WatchRepository(private val accounts: AccountRepository, private val unsent: ProgressDao) {
    suspend fun load(session: StoredSession, videoId: String): Watch {
        // What this device knows but could not send yet must count too.
        sendProgress(session)
        return accounts.call(session) { watch(it, videoId) }
    }

    /** A past broadcast of a Twitch channel. */
    suspend fun broadcast(session: StoredSession, id: String): Program.Broadcast = coroutineScope {
        sendProgress(session)
        val position = async {
            try {
                accounts.call(session) { broadcastPosition(it, id) }.position
            } catch (_: ApiException) {
                null // It then starts at the beginning.
            }
        }
        Program.Broadcast(id, accounts.call(session) { twitchVideo(it, id) }, position.await())
    }

    suspend fun comments(session: StoredSession, videoId: String, page: String?): CommentsPage =
        accounts.call(session) { comments(it, videoId, page) }

    suspend fun transcript(session: StoredSession, videoId: String, language: String?): Transcript =
        accounts.call(session) { transcript(it, videoId, language) }

    /** Stores where the user is, then tells the server if it can be reached. */
    suspend fun record(session: StoredSession, progress: ProgressReport.Entry) {
        unsent.put(ProgressRow(progress.service, progress.videoId, progress.position, progress.duration, progress.watchedAt))
        sendProgress(session)
    }

    private suspend fun sendProgress(session: StoredSession) {
        while (true) {
            val rows = unsent.oldest(BATCH)
            if (rows.isEmpty()) return
            val entries = rows.map { ProgressReport.Entry(it.videoId, it.position, it.duration, it.watchedAt, it.service) }
            try {
                accounts.call(session) { reportProgress(it, ProgressReport(entries)) }
            } catch (error: ApiException) {
                // Kept for the next time, unless the server will never take it.
                if ((error as? ApiException.Refused)?.status != HTTP_BAD_REQUEST) return
            }
            for (row in rows) unsent.delete(row.service, row.videoId, row.watchedAt)
        }
    }

    private companion object {
        /** The most entries the server takes at once. */
        const val BATCH = 50
        const val HTTP_BAD_REQUEST = 400
    }
}
