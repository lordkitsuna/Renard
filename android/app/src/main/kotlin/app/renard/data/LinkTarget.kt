package app.renard.data

import okhttp3.HttpUrl
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull

/** Where a link in a description or comment leads. */
sealed interface LinkTarget {
    /** A moment of the video itself, in seconds. */
    data class Moment(val seconds: Long) : LinkTarget

    data class Video(val id: String) : LinkTarget

    data class Channel(val id: String) : LinkTarget

    data class Playlist(val id: String) : LinkTarget

    data class Web(val url: String) : LinkTarget
}

/** The target of [href] below the video [current]; null if it is no web link. */
fun linkTarget(href: String, current: String): LinkTarget? {
    val url = href.toHttpUrlOrNull() ?: return null
    val path = url.pathSegments
    val video = when {
        url.host == "youtu.be" -> path[0]
        !url.isYouTube() -> return LinkTarget.Web(href)
        // YouTube's detour for links that leave it.
        path[0] == "redirect" -> return url.queryParameter("q")?.toHttpUrlOrNull()?.let { LinkTarget.Web(it.toString()) }
        path[0] == "watch" -> url.queryParameter("v")
        path[0] == "shorts" -> path.getOrNull(1)
        path[0] == "playlist" -> {
            val list = url.queryParameter("list")?.takeIf(PLAYLIST_ID::matches)
            return if (list == null) LinkTarget.Web(href) else LinkTarget.Playlist(list)
        }
        path[0] == "channel" && path.size == 2 -> return LinkTarget.Channel(path[1])
        else -> null
    }
    if (video == null || !VIDEO_ID.matches(video)) return LinkTarget.Web(href)
    if (video != current) return LinkTarget.Video(video)
    return LinkTarget.Moment(url.queryParameter("t")?.removeSuffix("s")?.toLongOrNull() ?: 0)
}

private fun HttpUrl.isYouTube() = host == "youtube.com" || host.endsWith(".youtube.com")

private val PLAYLIST_ID = Regex("[A-Za-z0-9_-]{1,128}")
private val VIDEO_ID = Regex("[A-Za-z0-9_-]{11}")

/** The times such as `1:02:03` in [text]: where they are, and their seconds. */
fun timesIn(text: String): List<Pair<IntRange, Long>> = TIME.findAll(text).map { match ->
    match.range to match.value.split(':').fold(0L) { total, part -> total * 60 + part.toLong() }
}.toList()

private val TIME = Regex("""(?<![\d:.])(?:\d{1,2}:[0-5]\d|\d{1,3}):[0-5]\d(?![\d:])""")
