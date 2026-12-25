package app.renard.data.api

import java.io.IOException
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withContext
import kotlinx.serialization.DeserializationStrategy
import kotlinx.serialization.SerializationException
import kotlinx.serialization.json.Json
import okhttp3.Call
import okhttp3.Callback
import okhttp3.HttpUrl
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import okhttp3.Response
import kotlin.coroutines.resumeWithException

/** Why a request gave no result. */
sealed class ApiException(message: String?, cause: Throwable? = null) : Exception(message, cause) {
    /** No answer: no network, an unknown host, a timeout, a bad certificate. */
    class Unreachable(cause: IOException) : ApiException(cause.message, cause)

    /** The server is on the local network and the app may not go there. */
    class LocalNetworkBlocked(cause: IOException) : ApiException(cause.message, cause)

    /** The server refused; [code] is the stable code of the `/x/` routes. */
    class Refused(val status: Int, val code: String?, message: String?) : ApiException(message)

    /** The answer is not one of Renard's. */
    class NotRenard(cause: Throwable? = null) : ApiException("unexpected answer", cause)
}

/** Where and as whom to call. */
data class Credentials(val server: HttpUrl, val token: String) {
    // Never the token: this may end up in a log.
    override fun toString(): String = "Credentials($server)"
}

/** The Renard server's HTTP API. */
class RenardApi(client: OkHttpClient = OkHttpClient()) {
    private val client = client.newBuilder()
        // Never from https to http.
        .followSslRedirects(false)
        .callTimeout(CALL_TIMEOUT_SECONDS, TimeUnit.SECONDS)
        .build()

    suspend fun signIn(server: HttpUrl, request: SignInRequest): SignedIn {
        val body = json.encodeToString(SignInRequest.serializer(), request).toRequestBody(JSON_TYPE)
        return call(Request.Builder().url(server.at("x/app/v1/sessions")).post(body).build(), SignedIn.serializer())
    }

    suspend fun me(credentials: Credentials): Me =
        call(credentials.request("x/app/v1/me").build(), Me.serializer())

    /** Signs the session [id] out. */
    suspend fun revokeSession(credentials: Credentials, id: String) {
        val request = credentials.request("x/app/v1/sessions/$id").delete().build()
        send(request)
    }

    private suspend fun <T> call(request: Request, body: DeserializationStrategy<T>): T {
        val text = send(request)
        return try {
            json.decodeFromString(body, text)
        } catch (error: SerializationException) {
            throw ApiException.NotRenard(error)
        }
    }

    /** The body of a successful answer. */
    private suspend fun send(request: Request): String = withContext(Dispatchers.IO) {
        val (response, text) = try {
            client.newCall(request).await().use { it to it.body.string() }
        } catch (error: LocalNetworkException) {
            throw ApiException.LocalNetworkBlocked(error)
        } catch (error: IOException) {
            throw ApiException.Unreachable(error)
        }
        if (response.isSuccessful) return@withContext text
        val error = try {
            json.decodeFromString(ErrorBody.serializer(), text)
        } catch (_: SerializationException) {
            // A proxy's error page, or another web server altogether.
            throw if (response.code == HTTP_NOT_FOUND) {
                ApiException.NotRenard()
            } else {
                ApiException.Refused(response.code, null, "HTTP ${response.code}")
            }
        }
        throw ApiException.Refused(response.code, error.code, error.message)
    }

    companion object {
        internal val json = Json { ignoreUnknownKeys = true }
        private val JSON_TYPE = "application/json".toMediaType()
        private const val CALL_TIMEOUT_SECONDS = 30L
        private const val HTTP_NOT_FOUND = 404
    }
}

/** The URL of [path] below a server address, which ends in a slash. */
private fun HttpUrl.at(path: String): HttpUrl = newBuilder().addPathSegments(path).build()

private fun Credentials.request(path: String): Request.Builder =
    Request.Builder().url(server.at(path)).header("Authorization", "Bearer $token")

private suspend fun Call.await(): Response = suspendCancellableCoroutine { continuation ->
    continuation.invokeOnCancellation { cancel() }
    enqueue(object : Callback {
        override fun onFailure(call: Call, e: IOException) = continuation.resumeWithException(e)

        override fun onResponse(call: Call, response: Response) =
            continuation.resume(response) { _, unused, _ -> unused.close() }
    })
}
