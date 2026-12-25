package app.renard.data

import app.renard.data.api.ApiException
import app.renard.data.api.Credentials
import app.renard.data.api.RenardApi
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.test.runTest
import mockwebserver3.MockResponse
import mockwebserver3.MockWebServer
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test

private class MemoryStore : SessionStore {
    override val state = MutableStateFlow<SessionState>(SessionState.SignedOut(""))

    override suspend fun save(session: StoredSession) {
        state.value = SessionState.SignedIn(session)
    }

    override suspend fun clear(id: String) {
        if ((state.value as? SessionState.SignedIn)?.session?.id == id) state.value = SessionState.SignedOut("")
    }
}

class AccountRepositoryTest {
    private val server = MockWebServer()
    private val store = MemoryStore()
    private var cacheCleared = false
    private val accounts = AccountRepository(RenardApi(), store, "Test phone") { cacheCleared = true }

    @Before
    fun start() = server.start()

    @After
    fun stop() = server.close()

    private fun answer(status: Int, body: String) = server.enqueue(MockResponse(code = status, body = body))

    private fun session(token: String = "secret") =
        StoredSession("s1", Credentials(server.url("/renard/"), token))

    private inline fun <reified T : Throwable> fails(crossinline block: suspend () -> Unit): T =
        assertThrows(T::class.java) { runTest { block() } }

    @Test
    fun signingInStoresTheSession() = runTest {
        answer(201, """{"token":"secret","session":{"id":"s1","deviceName":"Test phone","current":true}}""")
        accounts.signIn(server.url("/renard/"), "alice", "pw")
        assertEquals(SessionState.SignedIn(session()), store.state.value)
        val request = server.takeRequest()
        assertEquals("/renard/x/app/v1/sessions", request.url.encodedPath)
        assertEquals("""{"username":"alice","password":"pw","deviceName":"Test phone"}""", request.body?.utf8())
    }

    @Test
    fun aWrongPasswordStoresNothing() {
        answer(401, """{"error":"unauthorized","message":"wrong","code":"bad_credentials"}""")
        val error = fails<ApiException.Refused> { accounts.signIn(server.url("/"), "alice", "pw") }
        assertEquals("bad_credentials", error.code)
        assertTrue(store.state.value is SessionState.SignedOut)
    }

    @Test
    fun anotherWebServerIsRecognised() {
        answer(404, "<html>not found</html>")
        fails<ApiException.NotRenard> { accounts.signIn(server.url("/"), "alice", "pw") }
        answer(200, "<html>welcome</html>")
        fails<ApiException.NotRenard> { accounts.signIn(server.url("/"), "alice", "pw") }
    }

    @Test
    fun aRevokedSessionIsForgottenButAnOutageIsNot() = runTest {
        store.save(session())
        answer(503, """{"error":"service unavailable","code":"service_unavailable"}""")
        fails<ApiException.Refused> { accounts.me(session()) }
        assertTrue("kept through an outage", store.state.value is SessionState.SignedIn)
        assertFalse(cacheCleared)
        assertEquals("Bearer secret", server.takeRequest().headers["Authorization"])

        answer(401, """{"error":"unauthorized","code":"login_required"}""")
        fails<ApiException.Refused> { accounts.me(session()) }
        assertTrue(store.state.value is SessionState.SignedOut)
        assertTrue("another account must not see it", cacheCleared)
    }

    @Test
    fun signingOutWorksWithoutTheServer() = runTest {
        store.save(session())
        val offline = session()
        server.close()
        accounts.signOut(offline)
        assertTrue(store.state.value is SessionState.SignedOut)
    }

    @Test
    fun aTokenIsNeverInTheText() {
        assertFalse(session("very-secret").toString().contains("very-secret"))
    }
}
