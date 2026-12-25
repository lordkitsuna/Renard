package app.renard.data

import okhttp3.HttpUrl
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull

/** What a typed server address turned out to be. */
sealed interface ServerAddress {
    data class Valid(val url: HttpUrl) : ServerAddress

    /** Plain http: the password and token would travel readable. */
    data object NotHttps : ServerAddress

    data object Invalid : ServerAddress
}

/**
 * Reads a typed address. `https://` may be left out; a path is kept, for a
 * server behind a sub-path, while a query, fragment or credentials are not.
 */
fun parseServerAddress(typed: String): ServerAddress {
    val text = typed.trim()
    if (text.startsWith("http://", ignoreCase = true)) return ServerAddress.NotHttps
    val url = (if ("://" in text) text else "https://$text").toHttpUrlOrNull()
    if (text.isEmpty() || url == null || !url.isHttps) return ServerAddress.Invalid
    val path = url.encodedPath.trimEnd('/') + "/"
    val clean = url.newBuilder().username("").password("").encodedPath(path).query(null).fragment(null)
    return ServerAddress.Valid(clean.build())
}
