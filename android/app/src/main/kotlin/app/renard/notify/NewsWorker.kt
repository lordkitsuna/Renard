package app.renard.notify

import android.content.Context
import androidx.work.Constraints
import androidx.work.CoroutineWorker
import androidx.work.ExistingPeriodicWorkPolicy
import androidx.work.NetworkType
import androidx.work.PeriodicWorkRequestBuilder
import androidx.work.WorkManager
import androidx.work.WorkerParameters
import app.renard.RenardApp
import app.renard.data.SessionState
import app.renard.data.api.ApiException
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.flow.first

/** Asks the server now and then what is new; there is no push service. */
class NewsWorker(context: Context, parameters: WorkerParameters) : CoroutineWorker(context, parameters) {
    override suspend fun doWork(): Result {
        val container = (applicationContext as RenardApp).container
        val state = container.accounts.state.first { it != SessionState.Loading }
        val session = (state as? SessionState.SignedIn)?.session ?: return Result.success()
        try {
            container.news.tell(session, container.notifier::show)
        } catch (_: ApiException) {
            // The next round asks for all since the last answer.
        }
        return Result.success()
    }

    companion object {
        private const val NAME = "news"

        /** Android's shortest. */
        private const val MINUTES = 15L

        fun schedule(context: Context, on: Boolean) {
            val work = WorkManager.getInstance(context)
            if (!on) {
                work.cancelUniqueWork(NAME)
                return
            }
            val request = PeriodicWorkRequestBuilder<NewsWorker>(MINUTES, TimeUnit.MINUTES)
                .setConstraints(Constraints.Builder().setRequiredNetworkType(NetworkType.CONNECTED).build())
                .build()
            work.enqueueUniquePeriodicWork(NAME, ExistingPeriodicWorkPolicy.KEEP, request)
        }
    }
}
