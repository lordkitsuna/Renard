package app.renard.player

/** Seconds to start at: not for a barely begun or a finished video. */
fun resumeAt(position: Long?, duration: Long): Long {
    if (position == null || position <= BEGUN) return 0
    return if (duration > 0 && duration - position < FINISHED) 0 else position
}

// The web player's limits.
private const val BEGUN = 5L
private const val FINISHED = 10L
