package app.renard.data.api

import kotlinx.serialization.Serializable

/** What happened in the chosen channels; [cursor] asks for what comes next. */
@Serializable
data class News(val items: List<FeedItem>, val cursor: String)

/** The channels the user wants to be told about. */
@Serializable
data class ToldChannels(val channels: List<Channel>) {
    @Serializable
    data class Channel(
        val service: String,
        val channelId: String,
        /** New videos. */
        val uploads: Boolean,
        /** When it goes live. */
        val live: Boolean,
    )
}
