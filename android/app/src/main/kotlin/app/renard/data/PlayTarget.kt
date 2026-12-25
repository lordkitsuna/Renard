package app.renard.data

/** What a card leads to and the player plays. */
sealed interface PlayTarget {
    data class YouTube(val id: String) : PlayTarget

    /** A Twitch channel: its live stream, chat and past broadcasts. */
    data class TwitchChannel(val login: String) : PlayTarget

    /** A past broadcast of a Twitch channel. */
    data class TwitchBroadcast(val id: String) : PlayTarget
}
