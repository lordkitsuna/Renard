package app.renard.data

import app.renard.data.api.ApiException
import app.renard.data.api.ChatEvent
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
    /** Drops what was stored of an account's content. */
    private val clearCache: suspend () -> Unit,
) {
    val state: Flow<SessionState> = sessions.state

    suspend fun signIn(server: HttpUrl, username: String, password: String) {
        val answer = api.signIn(server, SignInRequest(username, password, deviceName))
        sessions.save(StoredSession(answer.session.id, Credentials(server, answer.token)))
    }

    suspend fun me(session: StoredSession): Me = call(session) { me(it) }

    /**
     * Runs a request as [session]. If the server no longer accepts the
     * session it is forgotten, which leads back to the sign-in form.
     */
    suspend fun <T> call(session: StoredSession, request: suspend RenardApi.(Credentials) -> T): T = try {
        api.request(session.credentials)
    } catch (error: ApiException.Refused) {
        if (error.signedOut) forget(session)
        throw error
    }

    fun chat(session: StoredSession, path: String): Flow<ChatEvent> = api.chat(session.credentials, path)

    /** Signs out here, and on the server if it can be reached. */
    suspend fun signOut(session: StoredSession) {
        try {
            api.revokeSession(session.credentials, session.id)
        } catch (_: ApiException) {
            // The session then stays in the user's list until it expires
            // or they revoke it; signing out here must work offline.
        }
        forget(session)
    }

    private suspend fun forget(session: StoredSession) {
        sessions.clear(session.id)
        clearCache()
    }
}
