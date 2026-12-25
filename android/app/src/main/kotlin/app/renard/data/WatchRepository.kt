package app.renard.data

import app.renard.data.api.ApiException
import app.renard.data.api.CommentsPage
import app.renard.data.api.ProgressReport
import app.renard.data.api.Transcript
import app.renard.data.api.Watch
import app.renard.data.cache.ProgressDao
import app.renard.data.cache.ProgressRow

/** Videos to watch, and how far they were watched. */
class WatchRepository(private val accounts: AccountRepository, private val unsent: ProgressDao) {
    suspend fun load(session: StoredSession, videoId: String): Watch {
        // What this device knows but could not send yet must count too.
        sendProgress(session)
        return accounts.call(session) { watch(it, videoId) }
    }

    suspend fun comments(session: StoredSession, videoId: String, page: String?): CommentsPage =
        accounts.call(session) { comments(it, videoId, page) }

    suspend fun transcript(session: StoredSession, videoId: String, language: String?): Transcript =
        accounts.call(session) { transcript(it, videoId, language) }

    /** Stores where the user is, then tells the server if it can be reached. */
    suspend fun record(session: StoredSession, progress: ProgressReport.Entry) {
        unsent.put(ProgressRow(progress.videoId, progress.position, progress.duration, progress.watchedAt))
        sendProgress(session)
    }

    private suspend fun sendProgress(session: StoredSession) {
        while (true) {
            val rows = unsent.oldest(BATCH)
            if (rows.isEmpty()) return
            val entries = rows.map { ProgressReport.Entry(it.videoId, it.position, it.duration, it.watchedAt) }
            try {
                accounts.call(session) { reportProgress(it, ProgressReport(entries)) }
            } catch (error: ApiException) {
                // Kept for the next time, unless the server will never take it.
                if ((error as? ApiException.Refused)?.status != HTTP_BAD_REQUEST) return
            }
            for (row in rows) unsent.delete(row.videoId, row.watchedAt)
        }
    }

    private companion object {
        /** The most entries the server takes at once. */
        const val BATCH = 50
        const val HTTP_BAD_REQUEST = 400
    }
}
