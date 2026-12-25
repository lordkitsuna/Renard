package app.renard.ui.watch

import android.app.PictureInPictureParams
import android.graphics.Rect
import android.os.Build
import android.util.Rational
import androidx.activity.ComponentActivity
import androidx.activity.compose.LocalActivity
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.core.app.PictureInPictureModeChangedInfo
import androidx.core.util.Consumer
import androidx.lifecycle.Lifecycle

/**
 * Lets the video go on in a small window when the user leaves the app while
 * it is [playing]; [picture] is where the video is on the screen,
 * [closed] is called when the user closes the window. Tells whether the
 * video is in it now.
 */
@Composable
fun pictureInPicture(playing: Boolean, picture: Rect?, closed: () -> Unit): Boolean {
    val activity = LocalActivity.current as? ComponentActivity ?: return false
    var active by remember { mutableStateOf(activity.isInPictureInPictureMode) }
    val wanted by rememberUpdatedState(playing)
    val onClosed by rememberUpdatedState(closed)
    DisposableEffect(activity) {
        val changed = Consumer<PictureInPictureModeChangedInfo> {
            active = it.isInPictureInPictureMode
            // Opened again, the activity would at least be started.
            if (!active && !activity.lifecycle.currentState.isAtLeast(Lifecycle.State.STARTED)) onClosed()
        }
        // From Android 12 on the system does it itself, more smoothly.
        val leaving = Runnable {
            if (wanted && Build.VERSION.SDK_INT < Build.VERSION_CODES.S) activity.enter()
        }
        activity.addOnPictureInPictureModeChangedListener(changed)
        activity.addOnUserLeaveHintListener(leaving)
        onDispose {
            activity.removeOnPictureInPictureModeChangedListener(changed)
            activity.removeOnUserLeaveHintListener(leaving)
            activity.allowAutomatic(false, null)
        }
    }
    LaunchedEffect(activity, playing, picture) { activity.allowAutomatic(playing, picture) }
    return active
}

private fun ComponentActivity.allowAutomatic(allow: Boolean, picture: Rect?) {
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S) return
    val shape = Rational(16, 9)
    setPictureInPictureParams(
        PictureInPictureParams.Builder()
            .setAspectRatio(shape)
            .setAutoEnterEnabled(allow)
            .setSourceRectHint(picture)
            .build(),
    )
}

private fun ComponentActivity.enter() {
    try {
        enterPictureInPictureMode(PictureInPictureParams.Builder().setAspectRatio(Rational(16, 9)).build())
    } catch (_: IllegalStateException) {
        // Devices without the feature: the sound goes on.
    }
}
