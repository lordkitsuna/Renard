package app.renard.ui.watch

import android.os.SystemClock
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import app.renard.R
import app.renard.player.Hold
import kotlinx.coroutines.delay

/** Counts down how long YouTube still holds the video back. */
@Composable
fun HoldNote(hold: Hold, modifier: Modifier = Modifier) {
    var left by remember(hold) { mutableLongStateOf(hold.secondsLeft()) }
    LaunchedEffect(hold) {
        while (left > 0) {
            delay(STEP_MS)
            left = hold.secondsLeft()
        }
    }
    if (left <= 0) return
    Text(
        stringResource(if (hold.adBreak) R.string.held_for_ads else R.string.held, left),
        modifier.background(Color.Black.copy(alpha = 0.7f), CircleShape).padding(horizontal = 14.dp, vertical = 6.dp),
        color = Color.White,
        textAlign = TextAlign.Center,
        style = MaterialTheme.typography.bodyMedium,
    )
}

/** Rounded up. */
private fun Hold.secondsLeft(): Long = (until - SystemClock.elapsedRealtime() + 999).coerceAtLeast(0) / 1000

private const val STEP_MS = 250L
