package app.renard.player

import app.renard.data.api.Watch

/** A part of a video that SponsorBlock's users marked; seconds. */
data class SkipSegment(val start: Double, val end: Double, val category: String)

/** What to do about a category, as in the web player. */
enum class SkipMode { AUTO, ASK, OFF }

/** The web player's defaults. */
val DEFAULT_SKIP_MODES: Map<String, SkipMode> = mapOf(
    "sponsor" to SkipMode.AUTO,
    "selfpromo" to SkipMode.ASK,
    "interaction" to SkipMode.ASK,
    "intro" to SkipMode.ASK,
    "outro" to SkipMode.ASK,
    "preview" to SkipMode.ASK,
    "music_offtopic" to SkipMode.ASK,
    "filler" to SkipMode.OFF,
)

/** Decides what to skip while one video plays. */
class Skipper(segments: List<Watch.Segment>, private val modes: Map<String, SkipMode> = DEFAULT_SKIP_MODES) {
    sealed interface Action {
        data object None : Action

        /** Go to the segment's end now. */
        data class Skip(val segment: SkipSegment) : Action

        /** Let the user decide. */
        data class Offer(val segment: SkipSegment) : Action
    }

    private val segments = segments.mapNotNull(::usable)

    // Skipped once: whoever goes back into a segment wants to see it.
    private val skipped = mutableSetOf<SkipSegment>()

    fun at(seconds: Double): Action {
        val inside = segments.filter { seconds >= it.start && seconds < it.end - MARGIN }
        inside.firstOrNull { modes[it.category] == SkipMode.AUTO && it !in skipped }?.let {
            skipped += it
            return Action.Skip(it)
        }
        return inside.firstOrNull { modes[it.category] == SkipMode.ASK }?.let(Action::Offer) ?: Action.None
    }

    private fun usable(entry: Watch.Segment): SkipSegment? {
        val (start, end) = entry.segment.takeIf { it.size == 2 } ?: return null
        val wanted = entry.actionType == "skip" && modes[entry.category].let { it != null && it != SkipMode.OFF }
        return if (wanted && end - start > MARGIN) SkipSegment(start, end, entry.category) else null
    }

    private companion object {
        /** Not worth a jump, in seconds. */
        const val MARGIN = 0.5
    }
}
