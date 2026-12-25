package app.renard.player

import app.renard.data.api.ProgressReport

/** Seconds to start at: not for a barely begun or a finished video. */
fun resumeAt(position: Long?, duration: Long): Long {
    if (position == null || position <= BEGUN) return 0
    return if (duration > 0 && duration - position < FINISHED) 0 else position
}

/** The second to start [this] at. */
fun Program.start(): Long = when (this) {
    is Program.Video -> resumeAt(video.position, video.duration)
    is Program.Live -> 0
    is Program.Broadcast -> resumeAt(position, video.lengthSeconds ?: 0)
}

/** What to tell the server at [position]; null if it keeps none of this. */
fun Program.progress(position: Long, now: Long): ProgressReport.Entry? = when (this) {
    is Program.Video -> if (video.kind == "video") {
        ProgressReport.Entry(video.id, position, video.duration.takeIf { it > 0 }, now)
    } else {
        null
    }
    is Program.Live -> null
    is Program.Broadcast -> ProgressReport.Entry(id, position, video.lengthSeconds, now, service = "twitch")
}

// The web player's limits.
private const val BEGUN = 5L
private const val FINISHED = 10L
