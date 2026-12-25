package app.renard.ui.watch

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.renard.R
import app.renard.data.PlayTarget
import app.renard.player.Playback

/** What plays while the user looks at other screens; tapping it goes back. */
@Composable
fun MiniPlayer(playback: Playback, open: (PlayTarget) -> Unit) {
    val now by playback.now.collectAsStateWithLifecycle()
    val current = now ?: return
    Surface(color = MaterialTheme.colorScheme.surfaceContainerHigh) {
        Row(
            Modifier.fillMaxWidth().clickable { open(current.program.target) }.padding(start = 16.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                current.program.title.orEmpty(),
                Modifier.weight(1f),
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                style = MaterialTheme.typography.bodyMedium,
            )
            if (current.playing) {
                IconButton(onClick = playback.player::pause) {
                    Icon(painterResource(R.drawable.ic_pause), stringResource(R.string.pause))
                }
            } else {
                IconButton(onClick = playback.player::play) {
                    Icon(painterResource(R.drawable.ic_play), stringResource(R.string.play))
                }
            }
            IconButton(onClick = playback::stop) {
                Icon(painterResource(R.drawable.ic_close), stringResource(R.string.close))
            }
        }
    }
}
