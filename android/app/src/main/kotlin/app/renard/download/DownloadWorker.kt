package app.renard.download

import android.annotation.SuppressLint
import android.app.Notification
import android.content.Context
import android.content.pm.ServiceInfo
import android.text.format.Formatter
import androidx.core.app.NotificationChannelCompat
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.work.BackoffPolicy
import androidx.work.Constraints
import androidx.work.CoroutineWorker
import androidx.work.ExistingWorkPolicy
import androidx.work.ForegroundInfo
import androidx.work.NetworkType
import androidx.work.OneTimeWorkRequestBuilder
import androidx.work.WorkManager
import androidx.work.WorkerParameters
import app.renard.R
import app.renard.RenardApp
import app.renard.data.SessionState
import app.renard.notify.mayNotify
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch

/** Brings the videos on the download list to this device. */
class DownloadWorker(context: Context, parameters: WorkerParameters) : CoroutineWorker(context, parameters) {
    override suspend fun doWork(): Result {
        val container = (applicationContext as RenardApp).container
        val state = container.accounts.state.first { it != SessionState.Loading }
        val session = (state as? SessionState.SignedIn)?.session ?: return Result.success()
        stayInForeground()
        return coroutineScope {
            val progress = launch { showProgress(container.downloads) }
            val complete = container.downloads.work(session)
            progress.cancel()
            if (complete) Result.success() else Result.retry()
        }
    }

    /** Lets a long download go on with the app closed. */
    // Before Android 10 services have no types and WorkManager leaves it out.
    @SuppressLint("InlinedApi")
    private suspend fun stayInForeground() {
        val channel = NotificationChannelCompat.Builder(CHANNEL, NotificationManagerCompat.IMPORTANCE_LOW)
            .setName(applicationContext.getString(R.string.downloads))
            .build()
        NotificationManagerCompat.from(applicationContext).createNotificationChannel(channel)
        try {
            setForeground(ForegroundInfo(NOTIFICATION, notification(null, 0), ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC))
        } catch (_: IllegalStateException) {
            // Android refuses it to work that begins in the background, which
            // then gets ten minutes at a time.
        }
    }

    // Lint does not see that `mayNotify` checks the permission.
    @SuppressLint("MissingPermission")
    private suspend fun showProgress(downloads: Downloads) {
        while (true) {
            delay(SHOW_EVERY_MS)
            val (id, bytes) = downloads.received.value ?: continue
            val download = downloads.all.value?.find { it.id == id } ?: continue
            if (!applicationContext.mayNotify()) continue
            NotificationManagerCompat.from(applicationContext).notify(NOTIFICATION, notification(download, bytes))
        }
    }

    private fun notification(download: Download?, bytes: Long): Notification {
        val builder = NotificationCompat.Builder(applicationContext, CHANNEL)
            .setSmallIcon(R.drawable.ic_launcher_monochrome)
            .setContentTitle(download?.video?.title ?: applicationContext.getString(R.string.downloads))
            .setOngoing(true)
            .setProgress(PERCENT, if (download == null) 0 else (bytes * PERCENT / download.size).toInt(), download == null)
        if (download != null) {
            val (here, all) = listOf(bytes, download.size).map { Formatter.formatShortFileSize(applicationContext, it) }
            builder.setContentText(applicationContext.getString(R.string.download_progress, here, all))
        }
        return builder.build()
    }

    companion object {
        private const val NAME = "downloads"
        private const val CHANNEL = "downloads"
        private const val NOTIFICATION = 2
        private const val SHOW_EVERY_MS = 1000L
        private const val PERCENT = 100
        private const val WAIT_SECONDS = 30L

        fun schedule(context: Context, schedule: Downloads.Schedule) {
            val work = WorkManager.getInstance(context)
            val policy = when (schedule) {
                Downloads.Schedule.NOW -> ExistingWorkPolicy.REPLACE
                Downloads.Schedule.AFTER -> ExistingWorkPolicy.APPEND_OR_REPLACE
                Downloads.Schedule.NEVER -> {
                    work.cancelUniqueWork(NAME)
                    return
                }
            }
            val request = OneTimeWorkRequestBuilder<DownloadWorker>()
                .setConstraints(Constraints.Builder().setRequiredNetworkType(NetworkType.CONNECTED).build())
                .setBackoffCriteria(BackoffPolicy.EXPONENTIAL, WAIT_SECONDS, TimeUnit.SECONDS)
                .build()
            work.enqueueUniqueWork(NAME, policy, request)
        }
    }
}
