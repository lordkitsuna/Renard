package app.renard.data

import app.renard.data.api.ContentItem
import app.renard.data.api.FeedItem
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class CardTest {
    private val item = FeedItem("youtube", "UCabc", "vid", "video", title = "T", uploaderName = "C")

    @Test
    fun aFeedItemLeadsToWhatPlaysIt() {
        val twitch = item.copy(service = "twitch", channelId = "77", login = "streamer", vodId = "123")
        val cases = mapOf(
            item to PlayTarget.YouTube("vid"),
            twitch.copy(kind = "live") to PlayTarget.TwitchChannel("streamer"),
            twitch.copy(kind = "vod") to PlayTarget.TwitchBroadcast("123"),
            twitch.copy(kind = "ended", vodId = null) to PlayTarget.TwitchChannel("streamer"),
        )
        for ((given, target) in cases) assertEquals(target, given.toCard().target)
        assertEquals("UCabc", item.toCard().channel?.id)
        assertEquals("streamer", twitch.toCard().channel?.login)
        assertNull("a Twitch id is no YouTube channel", twitch.toCard().channel?.id)
    }

    @Test
    fun unknownNumbersAreLeftOut() {
        val card = item.toCard()
        assertNull(card.duration)
        assertNull(card.views)
        assertNull(card.time)
        assertEquals("a premiere shows its start", 5L, item.copy(uploaded = 1, scheduledStartMs = 5).toCard().time)
    }

    @Test
    fun searchEntriesBecomeCards() {
        val video = ContentItem(url = "/watch?v=a-b", uploaderName = "C", uploaderUrl = "/channel/UCx").toCard()
        assertEquals("a-b", (video as Card.Video).youTubeId)
        assertEquals("UCx", video.channel?.id)
        val channel = ContentItem(type = "channel", url = "/channel/UCx", name = "C").toCard()
        assertEquals("UCx", (channel as Card.Channel).link.id)
        val playlist = ContentItem(type = "playlist", url = "/playlist?list=PL1", name = "P").toCard()
        assertEquals("PL1", (playlist as Card.Playlist).id)
        for (odd in listOf(ContentItem(), ContentItem(url = "/other"), ContentItem(type = "new", url = "/watch?v=a"))) {
            assertNull("$odd", odd.toCard())
        }
    }
}
