package app.renard.data.api

import java.io.IOException
import java.net.Inet6Address
import java.net.InetAddress
import okhttp3.Dns
import okhttp3.Interceptor
import okhttp3.Response

/** The server is on the local network, which the user has not allowed yet. */
class LocalNetworkException : IOException("local network access is not allowed")

/**
 * Fails requests to the local network at once while the app may not reach
 * it. Android 17 drops them silently, which looks like a dead server.
 */
class LocalNetworkGuard(
    private val dns: Dns = Dns.SYSTEM,
    private val allowed: () -> Boolean,
) : Interceptor {
    override fun intercept(chain: Interceptor.Chain): Response {
        val host = chain.request().url.host
        if (!allowed() && isLocal(host)) throw LocalNetworkException()
        return chain.proceed(chain.request())
    }

    // `.local` names cannot even be looked up without the permission.
    private fun isLocal(host: String): Boolean =
        host.endsWith(".local") || dns.lookup(host).any(InetAddress::isLocalNetwork)
}

/** Whether this is an address of a home or other private network. */
internal fun InetAddress.isLocalNetwork(): Boolean {
    if (isSiteLocalAddress || isLinkLocalAddress) return true
    val first = address[0].toInt() and 0xff
    val second = address[1].toInt() and 0xff
    return if (this is Inet6Address) {
        // Unique local addresses, fc00::/7.
        first and 0xfe == 0xfc
    } else {
        // Shared address space, 100.64.0.0/10.
        first == 100 && second and 0xc0 == 64
    }
}
