package app.renard.player

import app.renard.data.api.RenardApi
import app.renard.data.api.WatchReport
import org.junit.Assert.assertEquals
import org.junit.Test

class WatchReporterTest {
    private val sent = mutableListOf<String>()
    private val reporter = WatchReporter { sent += RenardApi.json.encodeToString(WatchReport.serializer(), it) }

    @Test
    fun aVideoIsReportedFromItsFirstPlayToItsEnd() {
        reporter.seek(from = 0.0, to = 5.0) // Where the user stopped last time.
        reporter.pause(5.0)
        reporter.play("aaaaaaaaaaa", 5.0)
        reporter.tick(10.0)
        reporter.seek(from = 10.5, to = 60.0)
        reporter.pause(61.0)
        reporter.end(61.0)
        reporter.pause(61.0)
        reporter.end(61.0)
        val expected = listOf(
            """{"videoId":"aaaaaaaaaaa","event":"play","position":5.0}""",
            """{"videoId":"aaaaaaaaaaa","event":"tick","position":10.0}""",
            """{"videoId":"aaaaaaaaaaa","event":"seek","position":60.0,"from":10.5}""",
            """{"videoId":"aaaaaaaaaaa","event":"pause","position":61.0}""",
            """{"videoId":"aaaaaaaaaaa","event":"end","position":61.0}""",
        )
        assertEquals(expected, sent)
    }
}
