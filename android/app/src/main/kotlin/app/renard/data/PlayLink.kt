package app.renard.data

import java.net.URI
import java.net.URISyntaxException

private const val PREFIX = "renard://play/"

/** An address of the target for a notification to carry. */
fun PlayTarget.toLink(): String = PREFIX + when (this) {
    is PlayTarget.YouTube -> "youtube/$id"
    is PlayTarget.TwitchChannel -> "twitch/$login"
    is PlayTarget.TwitchBroadcast -> "broadcast/$id"
}

/** What [toLink] wrote. Other apps can send anything, so it is checked. */
fun playTarget(link: String): PlayTarget? {
    val path = try {
        URI(link).takeIf { link.startsWith(PREFIX) }?.path
    } catch (_: URISyntaxException) {
        null
    }
    val (kind, id) = path?.split('/')?.drop(1)?.takeIf { it.size == 2 } ?: return null
    return when (kind) {
        "youtube" -> PlayTarget.YouTube(id).takeIf { VIDEO_ID.matches(id) }
        "twitch" -> PlayTarget.TwitchChannel(id).takeIf { twitchLogin(id) == id }
        "broadcast" -> PlayTarget.TwitchBroadcast(id).takeIf { BROADCAST_ID.matches(id) }
        else -> null
    }
}
