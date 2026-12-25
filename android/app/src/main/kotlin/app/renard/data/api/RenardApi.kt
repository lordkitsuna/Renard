package app.renard.data.api

import java.io.IOException
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withContext
import kotlinx.serialization.DeserializationStrategy
import kotlinx.serialization.SerializationException
import kotlinx.serialization.builtins.ListSerializer
import kotlinx.serialization.builtins.serializer
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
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
    class Refused(val status: Int, val code: String?, message: String?) : ApiException(message) {
        /** The session has ended. Outside `/x/` only the status says so. */
        val signedOut: Boolean
            get() = code == "login_required" || (status == HTTP_UNAUTHORIZED && code == null)

        private companion object {
            const val HTTP_UNAUTHORIZED = 401
        }
    }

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

    /** For answers that wait for YouTube. */
    private val patientClient = this.client.newBuilder()
        .callTimeout(PATIENT_TIMEOUT_SECONDS, TimeUnit.SECONDS)
        .readTimeout(PATIENT_TIMEOUT_SECONDS, TimeUnit.SECONDS)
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

    suspend fun feed(credentials: Credentials, group: String?, hideWatched: Boolean, before: String?): FeedPage =
        credentials.get(FeedPage.serializer(), "x/app/v1/feed", "group" to group, "hideWatched" to "$hideWatched", "before" to before)

    suspend fun watch(credentials: Credentials, videoId: String): Watch {
        val request = credentials.request("x/app/v1/watch/$videoId").build()
        return call(request, Watch.serializer(), patientClient)
    }

    suspend fun reportProgress(credentials: Credentials, report: ProgressReport) {
        val body = json.encodeToString(ProgressReport.serializer(), report).toRequestBody(JSON_TYPE)
        send(credentials.request("x/app/v1/progress").post(body).build())
    }

    /** The first comments, or the page [nextpage] names: more, or replies. */
    suspend fun comments(credentials: Credentials, videoId: String, nextpage: String?): CommentsPage {
        val path = if (nextpage == null) "comments/$videoId" else "nextpage/comments/$videoId"
        return credentials.get(CommentsPage.serializer(), path, "nextpage" to nextpage)
    }

    suspend fun transcript(credentials: Credentials, videoId: String, language: String?): Transcript =
        credentials.get(Transcript.serializer(), "x/transcript/$videoId", "lang" to language)

    suspend fun prefs(credentials: Credentials): Prefs = credentials.get(Prefs.serializer(), "x/preferences")

    /** Changes the named preferences and answers all of them. */
    suspend fun changePrefs(credentials: Credentials, change: JsonObject): Prefs {
        val body = change.toString().toRequestBody(JSON_TYPE)
        return call(credentials.request("x/preferences").patch(body).build(), Prefs.serializer())
    }

    suspend fun history(credentials: Credentials, before: String?): HistoryPage =
        credentials.get(HistoryPage.serializer(), "x/history", "before" to before)

    suspend fun forgetWatch(credentials: Credentials, videoId: String) {
        send(credentials.request("x/history/$videoId").delete().build())
    }

    suspend fun clearHistory(credentials: Credentials) {
        send(credentials.request("x/history").delete().build())
    }

    suspend fun historySettings(credentials: Credentials): HistorySettings =
        credentials.get(HistorySettings.serializer(), "x/history/settings")

    suspend fun setHistorySettings(credentials: Credentials, settings: HistorySettings): HistorySettings {
        val body = json.encodeToString(HistorySettings.serializer(), settings).toRequestBody(JSON_TYPE)
        return call(credentials.request("x/history/settings").put(body).build(), HistorySettings.serializer())
    }

    suspend fun ownPlaylists(credentials: Credentials): List<OwnPlaylist> =
        credentials.get(ListSerializer(OwnPlaylist.serializer()), "user/playlists")

    /** Changes the user's playlists; [change] is the end of the route's path. */
    suspend fun changePlaylists(credentials: Credentials, change: String, body: JsonObject) {
        send(credentials.request("user/playlists/$change").post(body.toString().toRequestBody(JSON_TYPE)).build())
    }

    /** Any user's or YouTube's playlist [id]. */
    suspend fun playlist(credentials: Credentials, id: String): PlaylistPage =
        credentials.get(PlaylistPage.serializer(), "playlists/$id")

    suspend fun moreOfPlaylist(credentials: Credentials, id: String, nextpage: String): ChannelStreams =
        credentials.get(ChannelStreams.serializer(), "nextpage/playlists/$id", "nextpage" to nextpage)

    suspend fun playlistPrefs(credentials: Credentials): List<PlaylistPref> =
        credentials.get(ListSerializer(PlaylistPref.serializer()), "x/playlist-prefs")

    suspend fun setPlaylistPref(credentials: Credentials, pref: PlaylistPref) {
        val body = json.encodeToString(PlaylistPref.serializer(), pref).toRequestBody(JSON_TYPE)
        send(credentials.request("x/playlist-prefs/${pref.playlistId}").put(body).build())
    }

    suspend fun cookies(credentials: Credentials): CookieStatus =
        credentials.get(CookieStatus.serializer(), "x/youtube/cookies")

    suspend fun saveCookies(credentials: Credentials, cookies: CookieText): CookieStatus {
        val body = json.encodeToString(CookieText.serializer(), cookies).toRequestBody(JSON_TYPE)
        return call(credentials.request("x/youtube/cookies").put(body).build(), CookieStatus.serializer())
    }

    /** Plays a video at YouTube with the saved cookies; [cookies] has the result. */
    suspend fun testCookies(credentials: Credentials) {
        send(credentials.request("x/youtube/cookies/test").post(ByteArray(0).toRequestBody()).build(), patientClient)
    }

    suspend fun removeCookies(credentials: Credentials) {
        send(credentials.request("x/youtube/cookies").delete().build())
    }

    suspend fun live(credentials: Credentials): LiveNow = credentials.get(LiveNow.serializer(), "x/live")

    suspend fun groups(credentials: Credentials): List<GroupEntry> =
        credentials.get(ListSerializer(GroupEntry.serializer()), "v1/subscriptions/groups")

    /** The first page, or the one [nextpage] of the page before names. */
    suspend fun search(credentials: Credentials, query: String, filter: String, nextpage: String?): SearchPage {
        val path = if (nextpage == null) "search" else "nextpage/search"
        return credentials.get(SearchPage.serializer(), path, "q" to query, "filter" to filter, "nextpage" to nextpage)
    }

    suspend fun suggestions(credentials: Credentials, query: String): List<String> =
        credentials.get(ListSerializer(String.serializer()), "suggestions", "query" to query)

    suspend fun channel(credentials: Credentials, id: String): ChannelPage =
        credentials.get(ChannelPage.serializer(), "channel/$id")

    suspend fun moreOfChannel(credentials: Credentials, id: String, nextpage: String): ChannelStreams =
        credentials.get(ChannelStreams.serializer(), "nextpage/channel/$id", "nextpage" to nextpage)

    suspend fun channelTab(credentials: Credentials, data: String, nextpage: String?): ChannelTabPage =
        credentials.get(ChannelTabPage.serializer(), "channels/tabs", "data" to data, "nextpage" to nextpage)

    suspend fun isSubscribed(credentials: Credentials, channelId: String): Boolean =
        credentials.get(Subscribed.serializer(), "subscribed", "channelId" to channelId).subscribed

    suspend fun setSubscribed(credentials: Credentials, channelId: String, subscribed: Boolean) {
        val body = json.encodeToString(ChannelRef.serializer(), ChannelRef(channelId)).toRequestBody(JSON_TYPE)
        send(credentials.request(if (subscribed) "subscribe" else "unsubscribe").post(body).build())
    }

    /** GETs [path]; parameters without a value are left out. */
    private suspend fun <T> Credentials.get(
        body: DeserializationStrategy<T>,
        path: String,
        vararg query: Pair<String, String?>,
    ): T {
        val url = server.at(path).newBuilder()
        for ((name, value) in query) if (value != null) url.addQueryParameter(name, value)
        return call(request(path).url(url.build()).build(), body)
    }

    private suspend fun <T> call(
        request: Request,
        body: DeserializationStrategy<T>,
        client: OkHttpClient = this.client,
    ): T {
        val text = send(request, client)
        return try {
            json.decodeFromString(body, text)
        } catch (error: SerializationException) {
            throw ApiException.NotRenard(error)
        }
    }

    /** The body of a successful answer. */
    private suspend fun send(request: Request, client: OkHttpClient = this.client): String = withContext(Dispatchers.IO) {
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
        internal val json = Json {
            ignoreUnknownKeys = true
            // A null where the model has a default reads as the default.
            coerceInputValues = true
        }
        private val JSON_TYPE = "application/json".toMediaType()
        private const val CALL_TIMEOUT_SECONDS = 30L
        const val PATIENT_TIMEOUT_SECONDS = 45L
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
