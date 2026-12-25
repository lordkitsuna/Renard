package app.renard.ui.watch

import androidx.compose.foundation.layout.size
import androidx.compose.material3.FilterChip
import androidx.compose.material3.FilterChipDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.renard.R
import app.renard.player.Playback

/** Leaves out the picture, or brings it back; also for what plays later. */
@Composable
fun AudioOnlyChip(playback: Playback) {
    val on by playback.audioOnly.collectAsStateWithLifecycle()
    FilterChip(
        selected = on,
        onClick = { playback.setAudioOnly(!on) },
        label = { Text(stringResource(R.string.audio_only)) },
        leadingIcon = {
            Icon(painterResource(R.drawable.ic_headphones), contentDescription = null, Modifier.size(FilterChipDefaults.IconSize))
        },
    )
}
