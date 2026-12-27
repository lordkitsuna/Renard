package app.renard.ui.watch

import android.graphics.Rect
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.width
import androidx.compose.material3.Button
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toAndroidRect
import androidx.compose.ui.layout.boundsInWindow
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.roundToIntRect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.renard.R
import app.renard.data.PlayTarget
import app.renard.player.NowPlaying
import app.renard.player.Playback
import app.renard.ui.common.segmentName

/**
 * The player on top of [below], with [beside] at its side if there is room
 * for that, or alone when it fills the screen or is in a small window. While something other than [target] plays, or nothing,
 * [instead] is in its place.
 */
@Composable
fun PlayerScreen(
    playback: Playback,
    target: PlayTarget,
    instead: @Composable () -> Unit,
    /** Seconds to mark on the time bar. */
    chapters: List<Long> = emptyList(),
    /** Only shown on wide screens; on others [below] has to contain it. */
    beside: @Composable ColumnScope.() -> Unit,
    below: @Composable ColumnScope.(now: NowPlaying?, wide: Boolean) -> Unit,
) {
    val now by playback.now.collectAsStateWithLifecycle()
    val audioOnly by playback.audioOnly.collectAsStateWithLifecycle()
    var chosen by rememberSaveable { mutableStateOf(false) }
    // Another video may still play while this one loads.
    val current = now?.takeIf { it.program.target == target }
    var picture by remember { mutableStateOf<Rect?>(null) }
    val small = pictureInPicture(playing = current?.playing == true && !audioOnly, picture, closed = playback.player::pause)
    val window = LocalWindowInfo.current.containerDpSize
    val sideways = window.width > window.height && window.height < COMPACT_HEIGHT
    val fullscreen = current != null && (chosen || sideways)
    if (fullscreen && !small && chosen) Fullscreen(leave = { chosen = false })

    val filling = fullscreen || small
    val wide = !filling && window.width >= WIDE
    Row(if (filling) Modifier.fillMaxSize().background(Color.Black) else Modifier.fillMaxSize().safeDrawingPadding()) {
        Column(Modifier.weight(1f)) {
            Box(
                if (filling) Modifier.fillMaxSize() else Modifier.fillMaxWidth().aspectRatio(16f / 9f).background(Color.Black),
                contentAlignment = Alignment.Center,
            ) {
                if (current == null) {
                    instead()
                    return@Box
                }
                VideoSurface(
                    playback,
                    chapters,
                    chosen,
                    controls = !small && !current.failed,
                    picture = !audioOnly,
                    { chosen = it },
                    Modifier.matchParentSize().onGloballyPositioned {
                        if (!small) picture = it.boundsInWindow().roundToIntRect().toAndroidRect()
                    },
                )
                val hold = current.hold
                if (hold != null && !small) {
                    HoldNote(hold, Modifier.align(Alignment.BottomCenter).padding(16.dp))
                }
                val offer = current.offer
                if (current.failed && !small) {
                    Failed(playback::retry)
                } else if (offer != null && !small) {
                    // Above the player's time bar.
                    Button(
                        onClick = playback::skipOffered,
                        modifier = Modifier.align(Alignment.BottomEnd).padding(end = 16.dp, bottom = 72.dp),
                    ) { Text(stringResource(R.string.skip, stringResource(segmentName(offer.category)))) }
                }
            }
            if (!filling) below(current, wide)
        }
        if (wide) Column(Modifier.width(BESIDE_WIDTH).fillMaxHeight(), content = beside)
    }
}

@Composable
private fun Failed(retry: () -> Unit) {
    Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Text(stringResource(R.string.playback_failed), color = Color.White, textAlign = TextAlign.Center)
        Button(onClick = retry) { Text(stringResource(R.string.retry)) }
    }
}

/** From here the player keeps a good size with something beside it. */
private val WIDE = 840.dp
private val BESIDE_WIDTH = 360.dp

/** Below this a phone lies on its side. */
private val COMPACT_HEIGHT = 480.dp
