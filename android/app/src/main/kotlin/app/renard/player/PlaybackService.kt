package app.renard.player

import android.app.PendingIntent
import android.content.Intent
import androidx.media3.session.MediaSession
import androidx.media3.session.MediaSessionService
import app.renard.MainActivity
import app.renard.RenardApp

/**
 * Keeps the app alive while it plays in the background, and offers the
 * player to the notification, the lock screen and headset buttons.
 */
class PlaybackService : MediaSessionService() {
    private var session: MediaSession? = null

    override fun onCreate() {
        super.onCreate()
        val open = Intent(this, MainActivity::class.java)
        val tap = PendingIntent.getActivity(this, 0, open, PendingIntent.FLAG_IMMUTABLE)
        val player = (application as RenardApp).container.playback.player
        session = MediaSession.Builder(this, player).setSessionActivity(tap).build().also(::addSession)
    }

    override fun onGetSession(controllerInfo: MediaSession.ControllerInfo): MediaSession? = session

    override fun onDestroy() {
        // The player itself belongs to `Playback`.
        session?.release()
        session = null
        super.onDestroy()
    }
}
