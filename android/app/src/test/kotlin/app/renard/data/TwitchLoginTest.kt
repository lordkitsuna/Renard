package app.renard.data

import org.junit.Assert.assertEquals
import org.junit.Test

class TwitchLoginTest {
    @Test
    fun namesAndLinksLeadToTheChannel() {
        val cases = mapOf(
            " Fox_1 " to "fox_1",
            "@fox" to "fox",
            "https://www.twitch.tv/Fox?tt=1" to "fox",
            "twitch.tv/fox/" to "fox",
            "https://www.twitch.tv/videos/12" to null,
            "two words" to null,
            "" to null,
        )
        for ((typed, login) in cases) assertEquals(typed, login, twitchLogin(typed))
    }
}
