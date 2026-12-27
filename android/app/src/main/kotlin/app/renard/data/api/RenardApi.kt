package app.renard.data.api

import java.io.File
import java.io.FileOutputStream
import java.io.IOException
import java.io.InputStream
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.channels.awaitClose
import kotlinx.coroutines.channels.trySendBlocking
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.callbackFlow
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
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull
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

    /** For answers that go on; the server sends something every 15 seconds. */
    private val streamClient = this.client.newBuilder()
        .callTimeout(0, TimeUnit.SECONDS)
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

    /** What is new since [since], the cursor of the previous answer. */
    suspend fun news(credentials: Credentials, since: String?): News =
        credentials.get(News.serializer(), "x/app/v1/notifications", "since" to since)

    suspend fun toldChannels(credentials: Credentials): ToldChannels =
        credentials.get(ToldChannels.serializer(), "x/app/v1/notifications/channels")

    /** Changes the channels named in [change] and answers all. */
    suspend fun tellAbout(credentials: Credentials, change: ToldChannels): ToldChannels {
        val body = json.encodeToString(ToldChannels.serializer(), change).toRequestBody(JSON_TYPE)
        return call(credentials.request("x/app/v1/notifications/channels").put(body).build(), ToldChannels.serializer())
    }

    suspend fun watch(credentials: Credentials, videoId: String): Watch {
        val request = credentials.request("x/app/v1/watch/$videoId").build()
        return call(request, Watch.serializer(), patientClient)
    }

    suspend fun reportProgress(credentials: Credentials, report: ProgressReport) {
        val body = json.encodeToString(ProgressReport.serializer(), report).toRequestBody(JSON_TYPE)
        send(credentials.request("x/app/v1/progress").post(body).build())
    }

    suspend fun reportWatching(credentials: Credentials, report: WatchReport) {
        val body = json.encodeToString(WatchReport.serializer(), report).toRequestBody(JSON_TYPE)
        send(credentials.request("x/watch-report").post(body).build())
    }

    suspend fun hold(credentials: Credentials, videoId: String): HoldState =
        credentials.get(HoldState.serializer(), "x/sabr-hold/$videoId")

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

    /** What the channel [login] streams; refused as `offline` if nothing. */
    suspend fun twitchStream(credentials: Credentials, login: String): TwitchStream =
        credentials.get(TwitchStream.serializer(), "x/streams/twitch/$login")

    suspend fun twitchVideo(credentials: Credentials, id: String): TwitchVideo =
        credentials.get(TwitchVideo.serializer(), "x/streams/twitch/vod/$id")

    suspend fun broadcastPosition(credentials: Credentials, id: String): BroadcastPosition =
        credentials.get(BroadcastPosition.serializer(), "x/app/v1/progress/twitch/$id")

    suspend fun broadcasts(credentials: Credentials, login: String, cursor: String?): BroadcastPage =
        credentials.get(BroadcastPage.serializer(), "x/channels/twitch/$login/videos", "cursor" to cursor)

    suspend fun followedChannels(credentials: Credentials): List<FollowedChannel> =
        credentials.get(ListSerializer(FollowedChannel.serializer()), "x/subscriptions")

    suspend fun followOnTwitch(credentials: Credentials, login: String): FollowResult {
        val body = json.encodeToString(FollowRequest.serializer(), FollowRequest(listOf(login))).toRequestBody(JSON_TYPE)
        return call(credentials.request("x/import/twitch").post(body).build(), FollowResult.serializer())
    }

    suspend fun unfollowOnTwitch(credentials: Credentials, id: String) {
        send(credentials.request("x/subscriptions/twitch/$id").delete().build())
    }

    suspend fun startTwitchLink(credentials: Credentials): LinkStart =
        call(credentials.request("x/twitch/link/start").post(ByteArray(0).toRequestBody()).build(), LinkStart.serializer())

    suspend fun twitchLink(credentials: Credentials, id: String): LinkState =
        credentials.get(LinkState.serializer(), "x/twitch/link/$id")

    suspend fun unlinkTwitch(credentials: Credentials) {
        send(credentials.request("x/twitch/account").delete().build())
    }

    suspend fun saveTwitchToken(credentials: Credentials, token: String): TwitchSessionStatus {
        val body = json.encodeToString(TwitchToken.serializer(), TwitchToken(token)).toRequestBody(JSON_TYPE)
        return call(credentials.request("x/twitch/session").put(body).build(), TwitchSessionStatus.serializer())
    }

    suspend fun removeTwitchToken(credentials: Credentials) {
        send(credentials.request("x/twitch/session").delete().build())
    }

    suspend fun downloadFormats(credentials: Credentials, videoId: String): DownloadFormats {
        val request = credentials.request("x/download/$videoId/formats").build()
        return call(request, DownloadFormats.serializer(), patientClient)
    }

    /** Appends to [file] what it lacks of [format]; tells [arrived] its length. */
    suspend fun download(
        credentials: Credentials,
        path: String,
        format: DownloadFormats.Format,
        file: File,
        arrived: (Long) -> Unit,
    ) {
        val have = withContext(Dispatchers.IO) { file.length() }
        if (have == format.size) return
        val url = credentials.server.at(path).newBuilder().addQueryParameter("itag", "${format.itag}").build()
        val request = credentials.request(path).url(url).header("Range", "bytes=$have-").build()
        store(request, file, append = true) { response ->
            // Another file by now: its end does not fit to this beginning.
            val range = response.header("Content-Range")
            if (range != "bytes $have-${format.size - 1}/${format.size}") throw ApiException.NotRenard()
            arrived
        }
    }

    /** Stores the picture at [address], which needs no session. */
    suspend fun picture(address: String, file: File) {
        val url = address.toHttpUrlOrNull() ?: return
        val new = file.resolveSibling("${file.name}.new")
        store(Request.Builder().url(url).build(), new, append = false) { {} }
        withContext(Dispatchers.IO) { new.renameTo(file) }
    }

    /** Writes a successful answer to [file]; [check] sees it first and gets told the length. */
    private suspend fun store(request: Request, file: File, append: Boolean, check: (Response) -> (Long) -> Unit) {
        suspendCancellableCoroutine { continuation ->
            val call = streamClient.newCall(request)
            continuation.invokeOnCancellation { call.cancel() }
            call.enqueue(object : Callback {
                override fun onFailure(call: Call, e: IOException) = continuation.resumeWithException(e.toApiException())

                override fun onResponse(call: Call, response: Response) {
                    val result = runCatching {
                        response.use {
                            if (!it.isSuccessful) throw refusal(it.code, it.body.string())
                            it.body.byteStream().copyTo(file, append, check(it))
                        }
                    }
                    continuation.resumeWith(result.recoverCatching { throw if (it is IOException) it.toApiException() else it })
                }
            })
        }
    }

    /** What happens in the live chat at [path], until the connection ends. */
    fun chat(credentials: Credentials, path: String): Flow<ChatEvent> = callbackFlow {
        val call = streamClient.newCall(credentials.request(path).build())
        call.enqueue(object : Callback {
            override fun onFailure(call: Call, e: IOException) {
                close(e.toApiException())
            }

            override fun onResponse(call: Call, response: Response) {
                val end = try {
                    response.use { if (it.isSuccessful) it.sendEvents() else refusal(it.code, it.body.string()) }
                } catch (error: IOException) {
                    error.toApiException()
                }
                close(end)
            }

            /** Null when the server ended the stream. */
            private fun Response.sendEvents(): ApiException? {
                while (true) {
                    val line = body.source().readUtf8Line() ?: return null
                    if (!line.startsWith(EVENT_DATA)) continue
                    val event = chatEvent(line.removePrefix(EVENT_DATA)) ?: continue
                    if (trySendBlocking(event).isFailure) return null
                }
            }
        })
        awaitClose { call.cancel() }
    }

    /** Part of the chat of a finished stream: from [offset] seconds, or [cursor]'s. */
    suspend fun chatPage(credentials: Credentials, path: String, offset: Long, cursor: String?): ChatPage =
        credentials.get(ChatPage.serializer(), path, "cursor" to cursor, "offset" to "$offset".takeIf { cursor == null })

    suspend fun chatAssets(credentials: Credentials, login: String): ChatAssets =
        credentials.get(ChatAssets.serializer(), "x/chat/twitch/$login/assets")

    suspend fun sendChat(credentials: Credentials, login: String, text: String) {
        val body = json.encodeToString(ChatText.serializer(), ChatText(text)).toRequestBody(JSON_TYPE)
        send(credentials.request("x/chat/twitch/$login/send").post(body).build())
    }

    suspend fun config(credentials: Credentials): ServerConfig = credentials.get(ServerConfig.serializer(), "config")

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

    /** [path] is one of the server's lookups by name, such as `@/{handle}`. */
    suspend fun namedChannel(credentials: Credentials, path: String): ChannelPage =
        credentials.get(ChannelPage.serializer(), path)

    suspend fun clip(credentials: Credentials, id: String): ClippedVideo =
        credentials.get(ClippedVideo.serializer(), "clips/$id")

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
        } catch (error: IOException) {
            throw error.toApiException()
        }
        if (response.isSuccessful) text else throw refusal(response.code, text)
    }

    private fun refusal(status: Int, body: String): ApiException = try {
        val error = json.decodeFromString(ErrorBody.serializer(), body)
        ApiException.Refused(status, error.code, error.message)
    } catch (_: SerializationException) {
        // A proxy's error page, or another web server altogether.
        if (status == HTTP_NOT_FOUND) ApiException.NotRenard() else ApiException.Refused(status, null, "HTTP $status")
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
        private const val EVENT_DATA = "data: "
    }
}

private fun IOException.toApiException(): ApiException =
    if (this is LocalNetworkException) ApiException.LocalNetworkBlocked(this) else ApiException.Unreachable(this)

private fun InputStream.copyTo(file: File, append: Boolean, arrived: (Long) -> Unit) {
    var length = if (append) file.length() else 0
    FileOutputStream(file, append).use { output ->
        val buffer = ByteArray(COPY_BYTES)
        while (true) {
            val count = read(buffer)
            if (count < 0) return
            output.write(buffer, 0, count)
            length += count
            arrived(length)
        }
    }
}

private const val COPY_BYTES = 64 * 1024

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
