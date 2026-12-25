package app.renard.player

import app.renard.data.PlayTarget
import app.renard.data.api.TwitchStream
import app.renard.data.api.TwitchVideo
import app.renard.data.api.Watch
import app.renard.download.LocalFiles

/** Something loaded that the player can play. */
sealed interface Program {
    val target: PlayTarget
    val title: String?
    val channel: String?
    val picture: String?

    /** Null if there is nothing to play yet. */
    val media: Watch.Media?

    /** Live now: it has no beginning to start at. */
    val isLive: Boolean

    data class Video(
        val video: Watch,
        /** Where it is on this device, if it is to be played from there. */
        val files: LocalFiles? = null,
        /** Its sound on this device, for playing without the picture. */
        val sound: LocalFiles? = null,
    ) : Program {
        override val isLive get() = video.kind == "live"
        override val target = PlayTarget.YouTube(video.id)
        override val title get() = video.title
        override val channel get() = video.channel.name
        override val picture get() = video.thumbnail
        override val media get() = video.media
    }

    /** What a Twitch channel streams now. */
    data class Live(val stream: TwitchStream) : Program {
        override val isLive get() = true
        override val target = PlayTarget.TwitchChannel(stream.login)
        override val title get() = stream.title
        override val channel get() = stream.name ?: stream.login
        override val picture get() = null
        override val media = hls(stream.playlistUrl)
    }

    /** A past broadcast of a Twitch channel. */
    data class Broadcast(
        val id: String,
        val video: TwitchVideo,
        /** Where the user stopped, in seconds. */
        val position: Long?,
    ) : Program {
        override val isLive get() = false
        override val target = PlayTarget.TwitchBroadcast(id)
        override val title get() = video.title
        override val channel get() = video.channel
        override val picture get() = null
        override val media = hls(video.hls)
    }
}

private fun hls(url: String) = Watch.Media(type = "hls", url = url, fallbackUrl = null)
