package app.renard.ui.watch

import android.content.pm.ActivityInfo
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.widget.FrameLayout
import androidx.activity.compose.BackHandler
import androidx.activity.compose.LocalActivity
import androidx.annotation.OptIn
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.content.ContextCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import androidx.media3.common.util.UnstableApi
import androidx.media3.ui.PlayerView
import app.renard.R
import app.renard.player.Playback

/** The picture with Media3's controls: seeking, quality, speed, captions. */
@OptIn(UnstableApi::class)
@Composable
fun VideoSurface(
    playback: Playback,
    /** Seconds to mark on the time bar. */
    chapters: List<Long>,
    fullscreen: Boolean,
    controls: Boolean,
    /** Without it the screen may turn off. */
    picture: Boolean,
    setFullscreen: (Boolean) -> Unit,
    modifier: Modifier = Modifier,
) {
    AndroidView(
        factory = { context ->
            PlayerView(context).apply {
                layoutParams = FrameLayout.LayoutParams(MATCH_PARENT, MATCH_PARENT)
                setShowNextButton(false)
                setShowPreviousButton(false)
                setShowSubtitleButton(true)
                setShowBuffering(PlayerView.SHOW_BUFFERING_WHEN_PLAYING)
                // Shown while there is no picture.
                defaultArtwork = ContextCompat.getDrawable(context, R.drawable.no_picture)
                player = playback.player
            }
        },
        modifier = modifier,
        onRelease = { it.player = null },
        update = { view ->
            view.useController = controls
            view.keepScreenOn = picture
            view.setFullscreenButtonClickListener(setFullscreen)
            view.setFullscreenButtonState(fullscreen)
            val starts = chapters.map { it * 1000 }.toLongArray()
            view.setExtraAdGroupMarkers(starts, BooleanArray(starts.size))
        },
    )
}

/** Hides the system bars and turns to landscape while on screen. */
@Composable
fun Fullscreen(leave: () -> Unit) {
    val activity = LocalActivity.current
    val view = LocalView.current
    BackHandler(onBack = leave)
    DisposableEffect(activity, view) {
        val window = activity?.window
        val bars = window?.let { WindowCompat.getInsetsController(it, view) }
        bars?.systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
        bars?.hide(WindowInsetsCompat.Type.systemBars())
        // Large screens ignore this and stay as they are.
        activity?.requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE
        onDispose {
            bars?.show(WindowInsetsCompat.Type.systemBars())
            activity?.requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED
        }
    }
}
