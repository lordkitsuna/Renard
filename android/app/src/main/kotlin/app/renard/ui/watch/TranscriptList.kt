package app.renard.ui.watch

import android.text.format.DateUtils
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.FilterChip
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import app.renard.data.api.ApiException
import app.renard.data.api.Transcript
import app.renard.ui.ErrorText
import app.renard.ui.Problem
import app.renard.ui.toErrorText
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch

data class TranscriptState(val transcript: Transcript? = null, val error: ErrorText? = null)

/** The spoken text of a video, loaded once it is looked at. */
class TranscriptLoader(
    private val scope: CoroutineScope,
    private val load: suspend (language: String?) -> Transcript,
) {
    private val mutableState = MutableStateFlow(TranscriptState())
    val state: StateFlow<TranscriptState> = mutableState.asStateFlow()
    private var job: Job? = null

    /** Loads it in the best language, unless it is there. */
    fun start() {
        if (job == null || mutableState.value.error != null) open(null)
    }

    fun open(language: String?) {
        job?.cancel()
        mutableState.value = TranscriptState()
        job = scope.launch {
            mutableState.value = try {
                TranscriptState(load(language))
            } catch (error: ApiException) {
                TranscriptState(error = error.toErrorText())
            }
        }
    }
}

/** The transcript as items of the watch screen's list; a line leads there. */
fun LazyListScope.transcript(loader: TranscriptLoader, state: TranscriptState, seek: (Double) -> Unit) {
    val transcript = state.transcript
    item(key = "transcript head") {
        LaunchedEffect(loader) { loader.start() }
        when {
            state.error != null -> Problem(state.error, retry = loader::start)
            transcript == null -> CircularProgressIndicator()
            transcript.tracks.size > 1 -> Row(
                Modifier.horizontalScroll(rememberScrollState()),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                // The server picks a track by its language only.
                for (track in transcript.tracks.distinctBy { it.code }) {
                    FilterChip(
                        selected = track.code == transcript.track.code,
                        onClick = { loader.open(track.code) },
                        label = { Text(track.name) },
                    )
                }
            }
        }
    }
    itemsIndexed(transcript?.cues.orEmpty(), key = { index, _ -> "cue:$index" }) { _, cue ->
        Row(
            Modifier.fillMaxWidth().clickable { seek(cue.startMs / 1000.0) },
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Text(DateUtils.formatElapsedTime(cue.startMs / 1000), color = MaterialTheme.colorScheme.primary)
            Text(cue.text)
        }
    }
}
