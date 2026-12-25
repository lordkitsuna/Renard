package app.renard.player

import app.renard.data.api.Credentials
import okhttp3.HttpUrl
import okhttp3.Interceptor
import okhttp3.Response

/**
 * Sends the session with the player's requests: the server hands a stream's
 * segments only to the user who opened it. The token goes to the server's
 * own origin and nowhere else; OkHttp drops it on a redirect to another host.
 */
class ServerAuth : Interceptor {
    @Volatile
    var credentials: Credentials? = null

    override fun intercept(chain: Interceptor.Chain): Response {
        val request = chain.request()
        val current = credentials
        if (current == null || !request.url.hasOriginOf(current.server)) return chain.proceed(request)
        return chain.proceed(request.newBuilder().header("Authorization", "Bearer ${current.token}").build())
    }
}

private fun HttpUrl.hasOriginOf(other: HttpUrl) =
    scheme == other.scheme && host == other.host && port == other.port
