package app.renard.data.api

import kotlinx.serialization.Serializable

// The bodies of docs/openapi.json that the app uses. ContractTest checks
// that the server promises every field that is required here.

@Serializable
data class SignInRequest(val username: String, val password: String, val deviceName: String)

@Serializable
data class SignedIn(val token: String, val session: DeviceSession)

@Serializable
data class DeviceSession(val id: String, val deviceName: String?)

@Serializable
data class Me(val account: Account, val youtube: YouTube, val twitch: Twitch, val server: Server) {
    @Serializable
    data class Account(val name: String, val isAdmin: Boolean)

    /** [state] is `unavailable`, `none`, `saved`, `kept` or `expired`. */
    @Serializable
    data class YouTube(val state: String)

    @Serializable
    data class Twitch(val linkedLogin: String?)

    @Serializable
    data class Server(val version: String)
}

/** The error body of the `/x/` routes; every field may be missing. */
@Serializable
data class ErrorBody(val message: String? = null, val code: String? = null)
