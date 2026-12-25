package app.renard.ui.settings

import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.os.Build
import android.provider.Settings
import androidx.annotation.RequiresApi
import androidx.annotation.StringRes
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import androidx.core.net.toUri
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.renard.R
import app.renard.data.SkipMode
import app.renard.ui.Problem
import app.renard.ui.common.segmentName

/** The heights the server accepts that are worth choosing on a phone. */
private val QUALITIES = listOf(null, 360, 480, 720, 1080, 1440, 2160)

private val THEMES = listOf("system" to R.string.theme_system, "dark" to R.string.theme_dark, "light" to R.string.theme_light)

@Composable
fun SettingsScreen(model: SettingsViewModel, back: () -> Unit) {
    val stored by model.prefs.collectAsStateWithLifecycle()
    val prefs = stored ?: return
    val modes by model.skipModes.collectAsStateWithLifecycle()
    val problem by model.problem.collectAsStateWithLifecycle()
    Column(
        Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(horizontal = 16.dp, vertical = 8.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        IconButton(onClick = back) { Icon(painterResource(R.drawable.ic_back), stringResource(R.string.back)) }
        Heading(R.string.settings_synced, R.string.settings_synced_hint)
        problem?.let { Problem(it, retry = model::refresh) }
        Toggle(R.string.setting_autoplay, prefs.autoplayNext, model::setAutoplay)
        Toggle(R.string.setting_hide_watched, prefs.feedHideWatched, model::setHideWatched)
        Choice(stringResource(R.string.setting_quality), QUALITIES, prefs.quality, model::setQuality) { height ->
            if (height == null) stringResource(R.string.quality_auto) else stringResource(R.string.quality_lines, height)
        }
        Choice(stringResource(R.string.setting_theme), THEMES, THEMES.find { it.first == prefs.theme }, { model.setTheme(it.first) }) {
            stringResource(it.second)
        }
        Heading(R.string.setting_skip, R.string.setting_skip_hint)
        for ((category, mode) in modes) {
            Choice(stringResource(segmentName(category)), SkipMode.entries, mode, { model.setSkipMode(category, it) }) {
                stringResource(
                    when (it) {
                        SkipMode.AUTO -> R.string.skip_auto
                        SkipMode.ASK -> R.string.skip_ask
                        SkipMode.OFF -> R.string.skip_off
                    },
                )
            }
        }
        Heading(R.string.setting_links, R.string.setting_links_hint)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            val context = LocalContext.current
            OutlinedButton(onClick = context::openLinkSettings) { Text(stringResource(R.string.setting_links_open)) }
        }
    }
}

@RequiresApi(Build.VERSION_CODES.S)
private fun Context.openLinkSettings() {
    try {
        startActivity(Intent(Settings.ACTION_APP_OPEN_BY_DEFAULT_SETTINGS, "package:$packageName".toUri()))
    } catch (_: ActivityNotFoundException) {
        // Some makers left the page out; the app's own page leads on.
        startActivity(Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, "package:$packageName".toUri()))
    }
}

@Composable
private fun Heading(@StringRes title: Int, @StringRes hint: Int) {
    Column {
        Text(stringResource(title), style = MaterialTheme.typography.titleLarge)
        Text(stringResource(hint), color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

@Composable
private fun Toggle(@StringRes label: Int, on: Boolean, change: (Boolean) -> Unit) {
    Row(
        Modifier.fillMaxWidth().toggleable(on, role = Role.Switch, onValueChange = change).padding(vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(stringResource(label), Modifier.weight(1f))
        Switch(checked = on, onCheckedChange = null)
    }
}

@Composable
private fun <T> Choice(label: String, options: List<T>, chosen: T?, choose: (T) -> Unit, name: @Composable (T) -> String) {
    Column {
        Text(label)
        FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            for (option in options) {
                FilterChip(selected = option == chosen, onClick = { choose(option) }, label = { Text(name(option)) })
            }
        }
    }
}
