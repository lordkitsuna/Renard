package app.renard.data

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class PlayLinkTest {
    @Test
    fun aLinkLeadsBackToItsTarget() {
        val targets = listOf(
            PlayTarget.YouTube("dQw4w9WgXcQ"),
            PlayTarget.TwitchChannel("some_one"),
            PlayTarget.TwitchBroadcast("123456"),
        )
        for (target in targets) assertEquals(target, playTarget(target.toLink()))
    }

    @Test
    fun otherAddressesLeadNowhere() {
        val links = listOf(
            "",
            "https://example.com/youtube/dQw4w9WgXcQ",
            "renard://play/youtube/short",
            "renard://play/youtube/dQw4w9WgXcQ/more",
            "renard://play/twitch/a%2Fb",
            "renard://play/broadcast/12x",
            "renard://play/other/1",
            "renard://play/youtube/not a link",
        )
        for (link in links) assertNull(link, playTarget(link))
    }
}
