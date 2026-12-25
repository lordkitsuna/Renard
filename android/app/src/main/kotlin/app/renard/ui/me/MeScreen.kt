package app.renard.ui.me

import androidx.annotation.StringRes
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.renard.R
import app.renard.data.api.Me
import app.renard.ui.Problem
import app.renard.ui.common.Confirm

/** Who is signed in and what their connections look like. */
@Composable
fun MeScreen(model: MeViewModel, openSettings: () -> Unit, openCookies: () -> Unit, openTwitch: () -> Unit) {
    val state by model.state.collectAsStateWithLifecycle()
    val hasDownloads by model.hasDownloads.collectAsStateWithLifecycle()
    var leaving by rememberSaveable { mutableStateOf(false) }
    LaunchedEffect(model) { model.load() }
    if (leaving) {
        val question = stringResource(R.string.sign_out_downloads)
        Confirm(question, stringResource(R.string.sign_out), act = model::signOut, close = { leaving = false })
    }
    Column(
        modifier = Modifier
            .fillMaxSize()
            .safeDrawingPadding()
            .verticalScroll(rememberScrollState())
            .padding(16.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        when (val current = state) {
            MeState.Loading -> CircularProgressIndicator(Modifier.align(Alignment.CenterHorizontally))
            is MeState.Failed -> {
                Problem(current.error, retry = model::load)
                Button(onClick = model::load) { Text(stringResource(R.string.retry)) }
            }
            is MeState.Loaded -> Details(current.me, model.server, openCookies, openTwitch)
        }
        Button(onClick = openSettings) { Text(stringResource(R.string.settings)) }
        OutlinedButton(onClick = { if (hasDownloads) leaving = true else model.signOut() }) {
            Text(stringResource(R.string.sign_out))
        }
    }
}

@Composable
private fun Details(me: Me, server: String, openCookies: () -> Unit, openTwitch: () -> Unit) {
    Text(me.account.name, style = MaterialTheme.typography.headlineMedium)
    if (me.account.isAdmin) {
        Text(stringResource(R.string.admin), color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
    Section(R.string.youtube, stringResource(youTubeText(me.youtube.state))) {
        if (me.youtube.state != "unavailable") {
            OutlinedButton(onClick = openCookies) { Text(stringResource(R.string.cookies_manage)) }
        }
    }
    val login = me.twitch.linkedLogin
    val twitch = if (login == null) {
        stringResource(R.string.twitch_none)
    } else {
        stringResource(R.string.twitch_linked, login)
    }
    Section(R.string.twitch, twitch) {
        OutlinedButton(onClick = openTwitch) { Text(stringResource(R.string.twitch_manage)) }
    }
    Section(R.string.server, stringResource(R.string.server_version, server, me.server.version))
}

@Composable
private fun Section(@StringRes title: Int, text: String, action: @Composable () -> Unit = {}) {
    Card(
        modifier = Modifier.fillMaxWidth(),
        colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainer),
    ) {
        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
            Text(stringResource(title), style = MaterialTheme.typography.titleMedium)
            Text(text, color = MaterialTheme.colorScheme.onSurfaceVariant)
            action()
        }
    }
}

/** The text of a YouTube state; one added by a newer server reads as saved. */
@StringRes
private fun youTubeText(state: String): Int = when (state) {
    "unavailable" -> R.string.youtube_unavailable
    "none" -> R.string.youtube_none
    "kept" -> R.string.youtube_kept
    "expired" -> R.string.youtube_expired
    else -> R.string.youtube_saved
}
