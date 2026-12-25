package app.renard.data

import android.content.Context
import androidx.datastore.core.DataStore
import androidx.datastore.preferences.core.Preferences
import androidx.datastore.preferences.core.edit
import androidx.datastore.preferences.core.stringPreferencesKey
import androidx.datastore.preferences.preferencesDataStore
import app.renard.data.api.Credentials
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.map
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull

/** A signed-in session: its id on the server and how to use it. */
data class StoredSession(val id: String, val credentials: Credentials)

/** Whether someone is signed in. */
sealed interface SessionState {
    data object Loading : SessionState

    /** [address] is the server last used, to fill the form with. */
    data class SignedOut(val address: String) : SessionState

    data class SignedIn(val session: StoredSession) : SessionState
}

/** Keeps the session between starts of the app. */
interface SessionStore {
    val state: Flow<SessionState>

    suspend fun save(session: StoredSession)

    /** Forgets the session [id], and only that; the server address stays. */
    suspend fun clear(id: String)
}

private val Context.sessionData: DataStore<Preferences> by preferencesDataStore("session")

/** A [SessionStore] in app-private storage, with the token encrypted. */
class DataStoreSessionStore(context: Context, private val cipher: TokenCipher) : SessionStore {
    private val data = context.sessionData

    override val state: Flow<SessionState> = data.data.map { stored ->
        val address = stored[SERVER].orEmpty()
        val server = address.toHttpUrlOrNull()
        val id = stored[SESSION_ID]
        val token = stored[SEALED_TOKEN]?.let(cipher::open)
        if (server == null || id == null || token == null) {
            SessionState.SignedOut(address)
        } else {
            SessionState.SignedIn(StoredSession(id, Credentials(server, token)))
        }
    }

    override suspend fun save(session: StoredSession) {
        val sealed = cipher.seal(session.credentials.token)
        data.edit { stored ->
            stored[SERVER] = session.credentials.server.toString()
            stored[SESSION_ID] = session.id
            stored[SEALED_TOKEN] = sealed
        }
    }

    override suspend fun clear(id: String) {
        data.edit { stored ->
            if (stored[SESSION_ID] == id) {
                stored.remove(SESSION_ID)
                stored.remove(SEALED_TOKEN)
            }
        }
    }

    private companion object {
        val SERVER = stringPreferencesKey("server")
        val SESSION_ID = stringPreferencesKey("session_id")
        val SEALED_TOKEN = stringPreferencesKey("sealed_token")
    }
}
