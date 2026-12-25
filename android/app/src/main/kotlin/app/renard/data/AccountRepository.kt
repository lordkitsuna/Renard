package app.renard.data

import app.renard.data.api.ApiException
import app.renard.data.api.Credentials
import app.renard.data.api.Me
import app.renard.data.api.RenardApi
import app.renard.data.api.SignInRequest
import kotlinx.coroutines.flow.Flow
import okhttp3.HttpUrl

/** Signing in and out, and who is signed in. */
class AccountRepository(
    private val api: RenardApi,
    private val sessions: SessionStore,
    private val deviceName: String,
) {
    val state: Flow<SessionState> = sessions.state

    suspend fun signIn(server: HttpUrl, username: String, password: String) {
        val answer = api.signIn(server, SignInRequest(username, password, deviceName))
        sessions.save(StoredSession(answer.session.id, Credentials(server, answer.token)))
    }

    /** The account; a session the server no longer accepts is forgotten. */
    suspend fun me(session: StoredSession): Me = try {
        api.me(session.credentials)
    } catch (error: ApiException.Refused) {
        if (error.code == LOGIN_REQUIRED) sessions.clear(session.id)
        throw error
    }

    /** Signs out here, and on the server if it can be reached. */
    suspend fun signOut(session: StoredSession) {
        try {
            api.revokeSession(session.credentials, session.id)
        } catch (_: ApiException) {
            // The session then stays in the user's list until it expires
            // or they revoke it; signing out here must work offline.
        }
        sessions.clear(session.id)
    }

    private companion object {
        const val LOGIN_REQUIRED = "login_required"
    }
}
