package app.renard.player

import android.app.PendingIntent
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import androidx.annotation.OptIn
import androidx.core.app.NotificationChannelCompat
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.app.ServiceCompat
import androidx.media3.common.Player
import androidx.media3.common.util.UnstableApi
import androidx.media3.session.DefaultMediaNotificationProvider
import androidx.media3.session.MediaSession
import androidx.media3.session.MediaSessionService
import app.renard.MainActivity
import app.renard.R
import app.renard.RenardApp
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.launch

/**
 * Keeps the app alive while it plays in the background, and offers the
 * player to the notification, the lock screen and headset buttons.
 */
@OptIn(UnstableApi::class)
class PlaybackService : MediaSessionService() {
    private var session: MediaSession? = null
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)

    override fun onCreate() {
        super.onCreate()
        val open = Intent(this, MainActivity::class.java)
        val tap = PendingIntent.getActivity(this, 0, open, PendingIntent.FLAG_IMMUTABLE)
        val playback = (application as RenardApp).container.playback
        val player = playback.player
        session = MediaSession.Builder(this, player).setSessionActivity(tap).build().also(::addSession)
        scope.launch {
            var loaded = false
            playback.loading.collect { loading ->
                if (loading) {
                    if (!player.isPlaying) showLoading(tap)
                    loaded = true
                } else if (loaded) {
                    showLoaded(playback)
                }
            }
        }
    }

    /** Media3 shows its notification only once there is something to play. */
    private fun showLoading(tap: PendingIntent) {
        val channel = NotificationChannelCompat.Builder(LOADING, NotificationManagerCompat.IMPORTANCE_LOW)
        NotificationManagerCompat.from(this).createNotificationChannel(channel.setName(getString(R.string.loading_channel)).build())
        val notification = NotificationCompat.Builder(this, LOADING)
            .setSmallIcon(R.drawable.ic_launcher_monochrome)
            .setContentTitle(getString(R.string.loading_video))
            .setContentIntent(tap)
            .build()
        val type = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK else 0
        try {
            // Media3's own notification has the same id and replaces it.
            ServiceCompat.startForeground(
                this,
                DefaultMediaNotificationProvider.DEFAULT_NOTIFICATION_ID,
                notification,
                type,
            )
        } catch (_: IllegalStateException) {
            // The user left before the service was up.
        }
    }

    /** What plays now has Media3's notification; else ours has to go. */
    private fun showLoaded(playback: Playback) {
        if (playback.now.value == null) {
            ServiceCompat.stopForeground(this, ServiceCompat.STOP_FOREGROUND_REMOVE)
            stopSelf()
        } else if (!playback.player.playWhenReady || playback.player.playbackState in STOPPED) {
            triggerNotificationUpdate()
        }
    }

    override fun onGetSession(controllerInfo: MediaSession.ControllerInfo): MediaSession? = session

    override fun onDestroy() {
        scope.cancel()
        // The player itself belongs to `Playback`.
        session?.release()
        session = null
        super.onDestroy()
    }

    private companion object {
        const val LOADING = "loading"
        val STOPPED = setOf(Player.STATE_IDLE, Player.STATE_ENDED)
    }
}
