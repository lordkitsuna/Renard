package app.renard.ui.common

import androidx.compose.material3.AlertDialog
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.res.stringResource
import app.renard.R

/** Asks before [act] does something that cannot be undone. */
@Composable
fun Confirm(question: String, action: String, act: () -> Unit, close: () -> Unit) {
    AlertDialog(
        onDismissRequest = close,
        text = { Text(question) },
        confirmButton = {
            TextButton(
                onClick = {
                    close()
                    act()
                },
            ) { Text(action) }
        },
        dismissButton = { TextButton(onClick = close) { Text(stringResource(R.string.cancel)) } },
    )
}

/** Asks for the name of a playlist; [save] gets it. */
@Composable
fun NameDialog(title: String, name: String, save: (String) -> Unit, close: () -> Unit) {
    var text by rememberSaveable { mutableStateOf(name) }
    AlertDialog(
        onDismissRequest = close,
        title = { Text(title) },
        text = {
            // The server takes up to 100 characters.
            OutlinedTextField(
                value = text,
                onValueChange = { text = it.take(MAX_NAME) },
                label = { Text(stringResource(R.string.playlist_name)) },
                singleLine = true,
            )
        },
        confirmButton = {
            TextButton(
                onClick = {
                    close()
                    save(text.trim())
                },
                enabled = text.isNotBlank(),
            ) { Text(stringResource(R.string.save)) }
        },
        dismissButton = { TextButton(onClick = close) { Text(stringResource(R.string.cancel)) } },
    )
}

private const val MAX_NAME = 100
