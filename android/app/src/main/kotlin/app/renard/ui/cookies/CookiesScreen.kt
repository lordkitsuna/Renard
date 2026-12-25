package app.renard.ui.cookies

import android.content.Context
import android.net.Uri
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts.OpenDocument
import androidx.annotation.StringRes
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.renard.R
import app.renard.data.api.CookieStatus
import app.renard.ui.Problem
import app.renard.ui.common.relativeTime
import java.io.IOException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** The most the server takes. */
private const val MAX_COOKIES = 32 * 1024

@Composable
fun CookiesScreen(model: CookiesViewModel, back: () -> Unit) {
    val state by model.state.collectAsStateWithLifecycle()
    // Not saved with the screen's state: that would write it to storage.
    var text by remember { mutableStateOf("") }
    var unreadable by remember { mutableStateOf(false) }
    val scope = rememberCoroutineScope()
    val context = LocalContext.current
    val pick = rememberLauncherForActivityResult(OpenDocument()) { file ->
        if (file != null) {
            scope.launch {
                val read = context.readText(file)
                unreadable = read == null
                if (read != null) text = read
            }
        }
    }
    Column(
        Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(horizontal = 16.dp, vertical = 8.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        IconButton(onClick = back) { Icon(painterResource(R.drawable.ic_back), stringResource(R.string.back)) }
        Text(stringResource(R.string.cookies_title), style = MaterialTheme.typography.titleLarge)
        Text(stringResource(R.string.cookies_risk))
        if (state.busy) LinearProgressIndicator(Modifier.fillMaxWidth())
        state.problem?.let { Problem(it, retry = model::load) }
        val status = state.status ?: return@Column
        Text(statusText(status), color = MaterialTheme.colorScheme.primary)
        if (status.stored) {
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Button(onClick = model::test, enabled = !state.busy) { Text(stringResource(R.string.cookies_test)) }
                OutlinedButton(onClick = model::remove, enabled = !state.busy) { Text(stringResource(R.string.cookies_remove)) }
            }
        }
        Text(stringResource(R.string.cookies_hint), color = MaterialTheme.colorScheme.onSurfaceVariant)
        OutlinedButton(onClick = { pick.launch(arrayOf("text/*", "application/octet-stream")) }) {
            Text(stringResource(R.string.cookies_file))
        }
        if (unreadable) Text(stringResource(R.string.cookies_file_bad), color = MaterialTheme.colorScheme.error)
        OutlinedTextField(
            value = text,
            onValueChange = { text = it },
            modifier = Modifier.fillMaxWidth(),
            label = { Text(stringResource(R.string.cookies_text)) },
            // A keyboard must not learn from it.
            keyboardOptions = KeyboardOptions(autoCorrectEnabled = false, keyboardType = KeyboardType.Password),
            minLines = 4,
            maxLines = 8,
        )
        Button(onClick = { model.save(text) { text = "" } }, enabled = text.isNotBlank() && !state.busy) {
            Text(stringResource(if (status.stored) R.string.cookies_replace else R.string.cookies_save))
        }
    }
}

@Composable
private fun statusText(status: CookieStatus): String {
    if (!status.stored) return stringResource(R.string.cookies_none)
    val saved = stringResource(R.string.cookies_saved, status.updatedAt?.let(::relativeTime).orEmpty())
    val result = status.lastTestResult ?: return "$saved ${stringResource(R.string.cookies_untested)}"
    return "$saved ${stringResource(resultText(result), status.lastTestAt?.let(::relativeTime).orEmpty())}"
}

@StringRes
private fun resultText(result: String): Int = when (result) {
    "working" -> R.string.cookies_working
    "bot_check" -> R.string.cookies_bot_check
    "expired" -> R.string.cookies_expired
    else -> R.string.cookies_invalid
}

/** The text of [file]; null if it cannot be read or is no cookie export. */
private suspend fun Context.readText(file: Uri): String? = withContext(Dispatchers.IO) {
    try {
        val bytes = contentResolver.openInputStream(file)?.use { input ->
            val buffer = ByteArray(MAX_COOKIES + 1)
            var size = 0
            while (size < buffer.size) {
                val read = input.read(buffer, size, buffer.size - size)
                if (read < 0) break
                size += read
            }
            buffer.copyOf(size)
        }
        bytes?.takeIf { it.size <= MAX_COOKIES }?.decodeToString()
    } catch (_: IOException) {
        null
    } catch (_: SecurityException) {
        null
    }
}
