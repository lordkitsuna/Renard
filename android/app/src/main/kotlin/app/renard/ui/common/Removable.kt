package app.renard.ui.common

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.FilledTonalIconButton
import androidx.compose.material3.Icon
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import app.renard.R

/** A card with a button on its picture that takes it out of the list. */
@Composable
fun Removable(remove: () -> Unit, card: @Composable () -> Unit) {
    Box {
        card()
        FilledTonalIconButton(onClick = remove, Modifier.align(Alignment.TopEnd).padding(4.dp)) {
            Icon(painterResource(R.drawable.ic_close), stringResource(R.string.remove))
        }
    }
}
