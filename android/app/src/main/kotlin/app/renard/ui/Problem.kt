package app.renard.ui

import android.Manifest
import android.annotation.SuppressLint
import android.content.Intent
import android.net.Uri
import android.provider.Settings
import androidx.activity.compose.LocalActivity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts.RequestPermission
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import app.renard.R

/**
 * Tells the user what went wrong. If the local network permission is what is
 * missing, offers to grant it and then calls [retry].
 */
@Composable
fun Problem(error: ErrorText, modifier: Modifier = Modifier, retry: () -> Unit) {
    Column(modifier, verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Text(error.text(), color = MaterialTheme.colorScheme.error)
        if (error.id == R.string.error_local_network) AllowLocalNetwork(retry)
    }
}

// Only shown where Android has the permission: see `LocalNetworkGuard`.
@SuppressLint("InlinedApi")
@Composable
private fun AllowLocalNetwork(granted: () -> Unit) {
    val activity = LocalActivity.current
    val permission = Manifest.permission.ACCESS_LOCAL_NETWORK
    val request = rememberLauncherForActivityResult(RequestPermission()) { allowed ->
        if (allowed) {
            granted()
        } else if (activity?.shouldShowRequestPermissionRationale(permission) == false) {
            // Android no longer asks after repeated refusals.
            val app = Uri.fromParts("package", activity.packageName, null)
            activity.startActivity(Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, app))
        }
    }
    Button(onClick = { request.launch(permission) }) { Text(stringResource(R.string.allow_local_network)) }
}
