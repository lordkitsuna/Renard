package app.renard.data.api

import kotlinx.serialization.DeserializationStrategy
import kotlinx.serialization.Serializable
import kotlinx.serialization.SerializationException
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive

@Serializable
data class ChatMessage(
    val id: String = "",
    val login: String = "",
    val displayName: String = "",
    /** `#rrggbb`, as the user chose it. */
    val color: String? = null,
    val text: String,
    val emotes: List<Emote> = emptyList(),
    /** The id of the message this one answers. */
    val replyTo: String? = null,
    /** Written with `/me`. */
    val isAction: Boolean = false,
    /** Seconds into the video; only in a replay. */
    val offsetSeconds: Long = 0,
) {
    /** The code points [start] to [end], both included, are a picture. */
    @Serializable
    data class Emote(val id: String, val start: Int, val end: Int, val url: String? = null)
}

/** What the channel's moderators allow; null is not said. */
@Serializable
data class RoomState(
    val slowSeconds: Long? = null,
    val followersOnlyMinutes: Long? = null,
    val emoteOnly: Boolean? = null,
    val subsOnly: Boolean? = null,
)

/** Something that happened in a live chat. */
sealed interface ChatEvent {
    data class Said(val message: ChatMessage) : ChatEvent

    /** A subscription, a raid, an announcement. */
    @Serializable
    data class Notice(val text: String) : ChatEvent

    /** The messages of [login] were taken back; of everyone if null. */
    @Serializable
    data class Cleared(val login: String? = null) : ChatEvent

    @Serializable
    data class Removed(val messageId: String? = null) : ChatEvent

    data class Room(val state: RoomState) : ChatEvent

    data object Connected : ChatEvent

    data object Disconnected : ChatEvent
}

/** Reads one event of the server's stream; null if this app knows none such. */
fun chatEvent(data: String): ChatEvent? = try {
    // An event without content is its bare name, others have one field.
    val json = RenardApi.json.parseToJsonElement(data)
    val (kind, body) = when (json) {
        is JsonPrimitive -> json.content to JsonNull
        is JsonObject -> json.entries.first().toPair()
        else -> "" to JsonNull
    }
    when (kind) {
        "message" -> ChatEvent.Said(body.read(ChatMessage.serializer()))
        "notice" -> body.read(ChatEvent.Notice.serializer())
        "clearChat" -> body.read(ChatEvent.Cleared.serializer())
        "clearMsg" -> body.read(ChatEvent.Removed.serializer())
        "roomState" -> ChatEvent.Room(body.read(RoomState.serializer()))
        "connected" -> ChatEvent.Connected
        "disconnected" -> ChatEvent.Disconnected
        else -> null
    }
} catch (_: SerializationException) {
    null
} catch (_: NoSuchElementException) {
    null
}

private fun <T> JsonElement.read(model: DeserializationStrategy<T>): T = RenardApi.json.decodeFromJsonElement(model, this)

/** A part of a finished chat; [nextCursor] leads on, null at the end. */
@Serializable
data class ChatPage(val messages: List<ChatMessage>, val nextCursor: String?)

/** The channel's emotes from BTTV, FFZ and 7TV by the word they replace. */
@Serializable
data class ChatAssets(val emotes: Map<String, Emote>) {
    /** One with [zeroWidth] is drawn over the emote before it. */
    @Serializable
    data class Emote(val url: String, val zeroWidth: Boolean)
}

@Serializable
data class ChatText(val text: String)

/** The part of `/config` that is needed for Twitch's own emotes. */
@Serializable
data class ServerConfig(val imageProxyUrl: String)
