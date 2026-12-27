package app.renard.data

import app.renard.data.api.BroadcastPage
import app.renard.data.api.BroadcastPosition
import app.renard.data.api.ChatAssets
import app.renard.data.api.ChatPage
import app.renard.data.api.ChatText
import app.renard.data.api.CookieStatus
import app.renard.data.api.CookieText
import app.renard.data.api.DownloadFormats
import app.renard.data.api.FeedPage
import app.renard.data.api.FollowRequest
import app.renard.data.api.FollowResult
import app.renard.data.api.FollowedChannel
import app.renard.data.api.HistoryPage
import app.renard.data.api.HistorySettings
import app.renard.data.api.HoldState
import app.renard.data.api.LinkStart
import app.renard.data.api.LinkState
import app.renard.data.api.LiveNow
import app.renard.data.api.Me
import app.renard.data.api.News
import app.renard.data.api.PlaylistPref
import app.renard.data.api.Prefs
import app.renard.data.api.ProgressReport
import app.renard.data.api.RenardApi
import app.renard.data.api.ServerConfig
import app.renard.data.api.SignInRequest
import app.renard.data.api.SignedIn
import app.renard.data.api.ToldChannels
import app.renard.data.api.Transcript
import app.renard.data.api.TwitchSessionStatus
import app.renard.data.api.TwitchStream
import app.renard.data.api.TwitchToken
import app.renard.data.api.TwitchVideo
import app.renard.data.api.Watch
import app.renard.data.api.WatchReport
import java.io.File
import kotlinx.serialization.descriptors.SerialDescriptor
import kotlinx.serialization.descriptors.StructureKind
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** Checks the app's models against the server's `docs/openapi.json`. */
class ContractTest {
    private val contract = RenardApi.json
        .parseToJsonElement(File(System.getProperty("renard.openapi")!!).readText())
        .jsonObject

    @Test
    fun answersCarryWhatTheAppReads() {
        reads(Me.serializer().descriptor, answer("/x/app/v1/me", "get", "200"), "Me")
        reads(SignedIn.serializer().descriptor, answer("/x/app/v1/sessions", "post", "201"), "SignedIn")
        reads(FeedPage.serializer().descriptor, answer("/x/app/v1/feed", "get", "200"), "FeedPage")
        reads(News.serializer().descriptor, answer("/x/app/v1/notifications", "get", "200"), "News")
        reads(ToldChannels.serializer().descriptor, answer("/x/app/v1/notifications/channels", "get", "200"), "ToldChannels")
        reads(LiveNow.serializer().descriptor, answer("/x/live", "get", "200"), "LiveNow")
        reads(Watch.serializer().descriptor, answer("/x/app/v1/watch/{videoId}", "get", "200"), "Watch")
        reads(Prefs.serializer().descriptor, answer("/x/preferences", "get", "200"), "Prefs")
        reads(Transcript.serializer().descriptor, answer("/x/transcript/{videoId}", "get", "200"), "Transcript")
        reads(HistoryPage.serializer().descriptor, answer("/x/history", "get", "200"), "HistoryPage")
        reads(HistorySettings.serializer().descriptor, answer("/x/history/settings", "get", "200"), "HistorySettings")
        reads(CookieStatus.serializer().descriptor, answer("/x/youtube/cookies", "get", "200"), "CookieStatus")
        val twitch = resolve(contract.obj("components").obj("schemas").obj("TwitchStream"))
        reads(TwitchStream.serializer().descriptor, twitch, "TwitchStream")
        reads(TwitchVideo.serializer().descriptor, answer("/x/streams/twitch/vod/{vodId}", "get", "200"), "TwitchVideo")
        val broadcasts = answer("/x/channels/twitch/{login}/videos", "get", "200")
        reads(BroadcastPage.serializer().descriptor, broadcasts, "BroadcastPage")
        val position = answer("/x/app/v1/progress/twitch/{vodId}", "get", "200")
        reads(BroadcastPosition.serializer().descriptor, position, "BroadcastPosition")
        val followed = answer("/x/subscriptions", "get", "200").obj("items")
        reads(FollowedChannel.serializer().descriptor, resolve(followed), "FollowedChannel")
        reads(FollowResult.serializer().descriptor, answer("/x/import/twitch", "post", "200"), "FollowResult")
        reads(LinkStart.serializer().descriptor, answer("/x/twitch/link/start", "post", "200"), "LinkStart")
        reads(LinkState.serializer().descriptor, answer("/x/twitch/link/{linkId}", "get", "200"), "LinkState")
        reads(TwitchSessionStatus.serializer().descriptor, answer("/x/twitch/session", "put", "200"), "TwitchSessionStatus")
        reads(ChatPage.serializer().descriptor, answer("/x/chat/youtube/replay/{videoId}", "get", "200"), "ChatPage")
        val emotes = answer("/x/chat/twitch/{login}/assets", "get", "200").obj("properties").obj("emotes")
        reads(ChatAssets.Emote.serializer().descriptor, resolve(emotes.obj("additionalProperties")), "ChatAssets.Emote")
        reads(ServerConfig.serializer().descriptor, answer("/config", "get", "200"), "ServerConfig")
        val formats = answer("/x/download/{videoId}/formats", "get", "200")
        reads(DownloadFormats.serializer().descriptor, formats, "DownloadFormats")
        reads(HoldState.serializer().descriptor, answer("/x/sabr-hold/{videoId}", "get", "200"), "HoldState")
        val prefs = answer("/x/playlist-prefs", "get", "200").obj("items")
        reads(PlaylistPref.serializer().descriptor, resolve(prefs), "PlaylistPref")
    }

    @Test
    fun requestsSendWhatTheServerRequires() {
        val body = operation("/x/app/v1/sessions", "post").obj("requestBody").schema()
        assertEquals(required(body), names(SignInRequest.serializer().descriptor))
        val cookies = operation("/x/youtube/cookies", "put").obj("requestBody").schema()
        assertEquals(required(cookies), names(CookieText.serializer().descriptor))
        val token = operation("/x/twitch/session", "put").obj("requestBody").schema()
        assertEquals(required(token), names(TwitchToken.serializer().descriptor))
        val follow = operation("/x/import/twitch", "post").obj("requestBody").schema()
        assertEquals(required(follow), names(FollowRequest.serializer().descriptor))
        val chat = operation("/x/chat/twitch/{login}/send", "post").obj("requestBody").schema()
        assertEquals(required(chat), names(ChatText.serializer().descriptor))
        val told = operation("/x/app/v1/notifications/channels", "put").obj("requestBody").schema()
        val channel = resolve(told.obj("properties").obj("channels").obj("items"))
        assertEquals(required(channel), names(ToldChannels.Channel.serializer().descriptor))
        val report = operation("/x/app/v1/progress", "post").obj("requestBody").schema()
        assertEquals(required(report), names(ProgressReport.serializer().descriptor))
        val entry = resolve(report.obj("properties").obj("entries").obj("items"))
        val sent = names(ProgressReport.Entry.serializer().descriptor)
        assertTrue("$sent has all required", sent.containsAll(required(entry)))
        assertTrue("$sent are all known", entry.obj("properties").keys.containsAll(sent))
        val watching = operation("/x/watch-report", "post").obj("requestBody").schema()
        val happened = WatchReport.serializer().descriptor
        assertTrue("all required", names(happened).containsAll(required(watching)))
        assertTrue("all known", watching.obj("properties").keys.containsAll(names(happened)))
        val events = watching.obj("properties").obj("event").getValue("enum").jsonArray.map { it.jsonPrimitive.content }
        assertEquals(events.toSet(), names(WatchReport.Event.serializer().descriptor))
    }

    private fun names(model: SerialDescriptor) = (0 until model.elementsCount).map(model::getElementName).toSet()

    private fun operation(path: String, method: String) = contract.obj("paths").obj(path).obj(method)

    private fun answer(path: String, method: String, status: String) =
        operation(path, method).obj("responses").obj(status).schema()

    private fun JsonObject.obj(name: String): JsonObject {
        assertNotNull("the contract has $name", this[name])
        return getValue(name).jsonObject
    }

    private fun JsonObject.schema() = resolve(obj("content").obj("application/json").obj("schema"))

    private fun resolve(schema: JsonObject): JsonObject {
        val name = schema["\$ref"]?.jsonPrimitive?.content?.substringAfterLast('/') ?: return schema
        return resolve(contract.obj("components").obj("schemas").obj(name))
    }

    private fun required(schema: JsonObject): Set<String> =
        (schema["required"] as? JsonArray).orEmpty().map { it.jsonPrimitive.content }.toSet()

    /** Every field of [model] is promised by [schema], null only if allowed. */
    private fun reads(model: SerialDescriptor, schema: JsonObject, at: String) {
        for (index in 0 until model.elementsCount) {
            val name = model.getElementName(index)
            val field = model.getElementDescriptor(index)
            // An optional object is written as "anyOf": the object, or null.
            val written = schema.obj("properties").obj(name)
            val variants = written["anyOf"]?.jsonArray?.map { it.jsonObject } ?: listOf(written)
            val (nulls, others) = variants.partition { it["type"] == JsonPrimitive("null") }
            assertTrue("$at.$name may be null", nulls.isEmpty() || field.isNullable)
            val property = resolve(others.single())
            if (!model.isElementOptional(index)) {
                assertTrue("$at.$name is always sent", name in required(schema))
            }
            val types = when (val type = property["type"]) {
                is JsonPrimitive -> listOf(type.contentOrNull)
                null -> emptyList()
                else -> type.jsonArray.map { it.jsonPrimitive.contentOrNull }
            }
            assertTrue("$at.$name may be null", "null" !in types || field.isNullable)
            when (field.kind) {
                StructureKind.CLASS -> reads(field, property, "$at.$name")
                StructureKind.LIST -> reads(field.getElementDescriptor(0), resolve(property.obj("items")), "$at.$name[]")
                else -> Unit
            }
        }
    }
}
