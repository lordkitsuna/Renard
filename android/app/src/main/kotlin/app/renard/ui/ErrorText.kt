package app.renard.ui

import androidx.annotation.StringRes
import androidx.compose.runtime.Composable
import androidx.compose.ui.res.stringResource
import app.renard.R
import app.renard.data.api.ApiException

/** A message for the user: a string resource and what to fill in. */
data class ErrorText(@param:StringRes val id: Int, val detail: String? = null) {
    @Composable
    fun text(): String = if (detail == null) stringResource(id) else stringResource(id, detail)
}

/** What to tell the user about a failed request. */
fun ApiException.toErrorText(): ErrorText = when (this) {
    is ApiException.Unreachable -> ErrorText(R.string.error_network)
    is ApiException.LocalNetworkBlocked -> ErrorText(R.string.error_local_network)
    is ApiException.NotRenard -> ErrorText(R.string.error_not_renard)
    is ApiException.Refused -> when (code) {
        "bad_credentials" -> ErrorText(R.string.error_credentials)
        "too_many_requests" -> ErrorText(R.string.error_limited)
        "login_required" -> ErrorText(R.string.error_signed_out)
        else -> ErrorText(R.string.error_server, message ?: "HTTP $status")
    }
}
