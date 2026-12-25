package app.renard.data

import org.junit.Assert.assertEquals
import org.junit.Test

class ServerAddressTest {
    @Test
    fun completesAndCleansWhatIsTyped() {
        val cases = mapOf(
            "renard.example.org" to "https://renard.example.org/",
            "  https://renard.example.org/ " to "https://renard.example.org/",
            "example.org:8443/renard" to "https://example.org:8443/renard/",
            "https://user:pw@example.org/a/?q=1#top" to "https://example.org/a/",
        )
        for ((typed, expected) in cases) {
            val parsed = parseServerAddress(typed)
            assertEquals(typed, expected, (parsed as ServerAddress.Valid).url.toString())
        }
    }

    @Test
    fun refusesPlainHttpAndNonsense() {
        assertEquals(ServerAddress.NotHttps, parseServerAddress("HTTP://example.org"))
        for (typed in listOf("", "   ", "ftp://example.org", "https://", "a b")) {
            assertEquals(typed, ServerAddress.Invalid, parseServerAddress(typed))
        }
    }
}
