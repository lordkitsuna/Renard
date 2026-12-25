package app.renard.player

import app.renard.data.api.Credentials
import app.renard.data.api.Watch
import mockwebserver3.MockResponse
import mockwebserver3.MockWebServer
import okhttp3.OkHttpClient
import okhttp3.Request
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class PlayerRulesTest {
    private fun segment(start: Double, end: Double, category: String, action: String = "skip") =
        Watch.Segment(listOf(start, end), category, action)

    @Test
    fun aSponsorIsSkippedOnceAndOthersAreOffered() {
        val skipper = Skipper(listOf(segment(10.0, 20.0, "sponsor"), segment(30.0, 40.0, "intro")))
        assertEquals(Skipper.Action.None, skipper.at(5.0))
        assertEquals(Skipper.Action.Skip(SkipSegment(10.0, 20.0, "sponsor")), skipper.at(10.2))
        assertEquals("went back on purpose", Skipper.Action.None, skipper.at(12.0))
        assertEquals(Skipper.Action.Offer(SkipSegment(30.0, 40.0, "intro")), skipper.at(30.0))
        assertEquals(Skipper.Action.None, skipper.at(40.0))
    }

    @Test
    fun unusableSegmentsAreIgnored() {
        val skipper = Skipper(
            listOf(
                segment(0.0, 9.0, "filler"),
                segment(0.0, 9.0, "unknown"),
                segment(0.0, 9.0, "sponsor", action = "mute"),
                segment(9.0, 0.0, "sponsor"),
                Watch.Segment(listOf(1.0), "sponsor", "skip"),
            ),
        )
        assertEquals(Skipper.Action.None, skipper.at(1.0))
    }

    @Test
    fun resumesOnlyInTheMiddle() {
        val cases = mapOf(null to 0L, 5L to 0L, 6L to 6L, 90L to 90L, 91L to 0L, 100L to 0L)
        for ((position, start) in cases) assertEquals("$position", start, resumeAt(position, 100))
        assertEquals("unknown duration", 50, resumeAt(50, -1))
    }

    @Test
    fun soundOnlyStreamsAreToldFromThoseWithAPicture() {
        val cases = mapOf(
            "mp4a.40.2" to true,
            "opus" to true,
            "avc1.4D401F,mp4a.40.2" to false,
            "mp4a.40.2, hvc1.1.6.L93.B0" to false,
            "avc1.4D401F" to false,
            "" to false,
            null to false,
        )
        for ((codecs, soundOnly) in cases) assertEquals("$codecs", soundOnly, isSoundOnly(codecs))
    }

    @Test
    fun theTokenGoesToTheServerOnly() {
        MockWebServer().use { server ->
            MockWebServer().use { other ->
                server.start()
                other.start()
                server.enqueue(MockResponse(code = 302, headers = okhttp3.Headers.headersOf("Location", other.url("/r").toString())))
                repeat(2) { other.enqueue(MockResponse()) }
                val auth = ServerAuth().apply { credentials = Credentials(server.url("/"), "secret") }
                val client = OkHttpClient.Builder().addInterceptor(auth).build()
                client.newCall(Request(server.url("/segment"))).execute().close()
                client.newCall(Request(other.url("/direct"))).execute().close()
                assertEquals("Bearer secret", server.takeRequest().headers["Authorization"])
                assertNull("after a redirect", other.takeRequest().headers["Authorization"])
                assertNull("another host", other.takeRequest().headers["Authorization"])
            }
        }
    }
}
