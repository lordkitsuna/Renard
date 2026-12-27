package app.renard.player

import app.renard.data.api.WatchReport
import app.renard.data.api.WatchReport.Event

/**
 * Says what the player does with a YouTube video, in the server's terms.
 * The server decides what of it YouTube hears. Positions are in seconds.
 */
class WatchReporter(private val send: (WatchReport) -> Unit) {
    /** The video being watched, from its first play to its end. */
    private var watched: String? = null

    /** Also after a stall: a second play changes nothing. */
    fun play(videoId: String, position: Double) {
        watched = videoId
        report(Event.PLAY, position)
    }

    fun pause(position: Double) = report(Event.PAUSE, position)

    fun seek(from: Double, to: Double) = report(Event.SEEK, to, from)

    /** It still plays. */
    fun tick(position: Double) = report(Event.TICK, position)

    /** It is over, or the user leaves it. */
    fun end(position: Double) {
        report(Event.END, position)
        watched = null
    }

    private fun report(event: Event, position: Double, from: Double? = null) {
        send(WatchReport(watched ?: return, event, position, from))
    }
}
