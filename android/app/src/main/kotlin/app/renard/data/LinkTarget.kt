package app.renard.data

import okhttp3.HttpUrl
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull

/** Where a link leads: one in a text, or one another app hands over. */
sealed interface LinkTarget {
    /** A moment of the video itself, in seconds. */
    data class Moment(val seconds: Long) : LinkTarget

    data class Play(
        val target: PlayTarget,
        /** Seconds; null to go on where the user stopped. */
        val start: Long? = null,
        /** The playlist the video is watched in. */
        val list: String? = null,
    ) : LinkTarget

    data class Channel(val id: String) : LinkTarget

    /** A channel by its name in the address; [path] is the server's route for it. */
    data class NamedChannel(val path: String) : LinkTarget

    data class Playlist(val id: String) : LinkTarget

    data class Clip(val id: String) : LinkTarget

    data class Search(val query: String) : LinkTarget

    data class Web(val url: String) : LinkTarget
}

/**
 * The target of [href], below the video [current] if there is one; null if
 * it is no web link. The server's `youtube_urls.rs` knows the same forms.
 */
fun linkTarget(href: String, current: String? = null): LinkTarget? {
    val url = href.toHttpUrlOrNull() ?: return null
    // YouTube's detour for links that leave it.
    if (url.isYouTube() && url.pathSegments[0] == "redirect") {
        return url.queryParameter("q")?.toHttpUrlOrNull()?.let { LinkTarget.Web(it.toString()) }
    }
    val target = when {
        url.host == "youtu.be" -> url.video(url.pathSegments[0])
        url.isYouTube() -> url.youTubeTarget()
        url.isOn("twitch.tv") -> url.twitchTarget()
        else -> null
    } ?: return LinkTarget.Web(href)
    val here = target is LinkTarget.Play && target.target == current?.let(PlayTarget::YouTube)
    return if (here) LinkTarget.Moment(target.start ?: 0) else target
}

/** The first web address in a [text] that was shared. */
fun addressIn(text: String): String? = ADDRESS.find(text)?.value

private val ADDRESS = Regex("""https?://[^\s<>"]+""")

private fun HttpUrl.isOn(site: String) = host == site || host.endsWith(".$site")

private fun HttpUrl.isYouTube() = isOn("youtube.com") || isOn("youtube-nocookie.com")

private fun HttpUrl.youTubeTarget(): LinkTarget? {
    val (first, second) = pathSegments + ""
    return when (first) {
        "watch" -> video(queryParameter("v"))
        "shorts", "live", "embed", "v" -> video(second)
        "playlist" -> list()?.let(LinkTarget::Playlist)
        "channel" -> second.takeIf(CHANNEL_ID::matches)?.let(LinkTarget::Channel)
        "clip" -> second.takeIf(CLIP_ID::matches)?.let(LinkTarget::Clip)
        "results" -> queryParameter("search_query")?.takeIf { it.isNotBlank() }?.let(LinkTarget::Search)
        "c", "user" -> second.takeIf(CHANNEL_NAME::matches)?.let { LinkTarget.NamedChannel("$first/$it") }
        else -> first.removePrefix("@").takeIf { it != first && CHANNEL_NAME.matches(it) }
            ?.let { LinkTarget.NamedChannel("@/$it") }
    }
}

private fun HttpUrl.video(id: String?): LinkTarget? {
    if (id == null || !VIDEO_ID.matches(id)) return null
    return LinkTarget.Play(PlayTarget.YouTube(id), start(), list())
}

private fun HttpUrl.list(): String? = queryParameter("list")?.takeIf(PLAYLIST_ID::matches)

private fun HttpUrl.twitchTarget(): LinkTarget? {
    if (host !in TWITCH_HOSTS) return null
    val (first, second, third) = pathSegments + listOf("", "")
    val broadcast = when {
        first == "videos" -> second
        second == "v" || second == "video" -> third
        else -> null
    }
    return when {
        broadcast != null ->
            broadcast.takeIf(BROADCAST_ID::matches)?.let { LinkTarget.Play(PlayTarget.TwitchBroadcast(it), start()) }
        // The app has no clips.
        second == "clip" || first in TWITCH_PAGES -> null
        else -> twitchLogin(first)?.let { LinkTarget.Play(PlayTarget.TwitchChannel(it)) }
    }
}

/** The moment the address names, as `90`, `90s` or `1h2m3s`. */
private fun HttpUrl.start(): Long? {
    val (hours, minutes, seconds) = (queryParameter("t") ?: queryParameter("start"))
        ?.let(START::matchEntire)?.destructured ?: return null
    return (hours.toLongOrNull() ?: 0) * 3600 + (minutes.toLongOrNull() ?: 0) * 60 + (seconds.toLongOrNull() ?: 0)
}

private val START = Regex("""(?:(\d{1,2})h)?(?:(\d{1,4})m)?(?:(\d{1,6})s?)?""")
private val PLAYLIST_ID = Regex("[A-Za-z0-9_-]{1,128}")
private val CLIP_ID = Regex("[A-Za-z0-9_-]{1,64}")
private val CHANNEL_ID = Regex("UC[A-Za-z0-9_-]{22}")

/** Handles may be in any script; nothing in them may change the path. */
private val CHANNEL_NAME = Regex("""[\p{L}\p{M}\p{N}_.·-]{1,100}""")
internal val VIDEO_ID = Regex("[A-Za-z0-9_-]{11}")
internal val BROADCAST_ID = Regex("[0-9]{1,20}")

private val TWITCH_HOSTS = setOf("twitch.tv", "www.twitch.tv", "m.twitch.tv")

/** First parts of an address that are no channel. */
private val TWITCH_PAGES = setOf(
    "", "activate", "directory", "downloads", "drops", "friends", "inventory", "jobs", "login", "logout", "messages", "p",
    "popout", "prime", "search", "settings", "signup", "store", "subscriptions", "turbo", "user", "wallet",
)

/** The times such as `1:02:03` in [text]: where they are, and their seconds. */
fun timesIn(text: String): List<Pair<IntRange, Long>> = TIME.findAll(text).map { match ->
    match.range to match.value.split(':').fold(0L) { total, part -> total * 60 + part.toLong() }
}.toList()

private val TIME = Regex("""(?<![\d:.])(?:\d{1,2}:[0-5]\d|\d{1,3}):[0-5]\d(?![\d:])""")
