package app.renard.notify

import android.Manifest
import android.annotation.SuppressLint
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import androidx.core.app.NotificationChannelCompat
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.net.toUri
import app.renard.MainActivity
import app.renard.R
import app.renard.data.Card
import app.renard.data.toLink

/** Tells the user about new videos and streams. */
class Notifier(private val context: Context) {
    private val manager = NotificationManagerCompat.from(context)

    /** Shows the newest of [cards], one notification each. */
    // Lint does not see that `mayNotify` checks the permission.
    @SuppressLint("MissingPermission")
    fun show(cards: List<Card.Video>) {
        if (cards.isEmpty() || !context.mayNotify()) return
        createChannels()
        for (card in cards.take(MOST)) {
            val live = card.status == Card.Status.LIVE
            val owner = card.channel?.name.orEmpty()
            val open = Intent(context, MainActivity::class.java).setData(card.target.toLink().toUri())
            val notification = NotificationCompat.Builder(context, if (live) LIVE else UPLOADS)
                .setSmallIcon(R.drawable.ic_launcher_monochrome)
                .setContentTitle(if (live) context.getString(R.string.news_live, owner) else owner)
                .setContentText(card.title)
                .setStyle(NotificationCompat.BigTextStyle().bigText(card.title))
                .setCategory(NotificationCompat.CATEGORY_SOCIAL)
                .setContentIntent(PendingIntent.getActivity(context, 0, open, PendingIntent.FLAG_IMMUTABLE))
                .setAutoCancel(true)
            card.time?.let { notification.setWhen(it).setShowWhen(true) }
            // The same video again replaces its notification.
            manager.notify(card.key, NEWS_ID, notification.build())
        }
    }

    /** What was shown belongs to an account that is gone. */
    fun clear() = manager.cancelAll()

    private fun createChannels() {
        for ((id, name) in listOf(UPLOADS to R.string.news_uploads_channel, LIVE to R.string.news_live_channel)) {
            val channel = NotificationChannelCompat.Builder(id, NotificationManagerCompat.IMPORTANCE_DEFAULT)
            manager.createNotificationChannel(channel.setName(context.getString(name)).build())
        }
    }

    private companion object {
        const val UPLOADS = "uploads"
        const val LIVE = "live"
        const val NEWS_ID = 1

        /** Android shows an app's first 50 only; far fewer are of use. */
        const val MOST = 20
    }
}

/** Before Android 13 every app may. */
fun Context.mayNotify(): Boolean = Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU ||
    checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED
