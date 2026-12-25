package app.renard.data

import org.junit.Assert.assertEquals
import org.junit.Test

class LinkTargetTest {
    private fun video(start: Long? = null, list: String? = null) =
        LinkTarget.Play(PlayTarget.YouTube("9bBRJM7ZaaU"), start, list)

    @Test
    fun linksOpenWhereTheyBelong() {
        val here = "dQw4w9WgXcQ"
        val channel = "UCXuqSBlHAE6Xw-yeJA0Tunw"
        val cases = mapOf(
            "https://www.youtube.com/watch?v=$here&t=75" to LinkTarget.Moment(75),
            "https://youtu.be/$here?t=75s" to LinkTarget.Moment(75),
            "https://www.youtube.com/watch?v=9bBRJM7ZaaU&t=5" to video(5),
            "https://www.youtube.com/shorts/9bBRJM7ZaaU" to video(),
            "https://www.youtube.com/channel/$channel" to LinkTarget.Channel(channel),
            "https://www.youtube.com/playlist?list=PL_1-a" to LinkTarget.Playlist("PL_1-a"),
            "https://www.youtube.com/playlist?list=../x" to LinkTarget.Web("https://www.youtube.com/playlist?list=../x"),
            "https://www.youtube.com/redirect?q=https%3A%2F%2Fexample.com%2Fa&v=x" to LinkTarget.Web("https://example.com/a"),
            "https://www.youtube.com/redirect?q=intent%3A%2F%2Fx" to null,
            "https://www.youtube.com/hashtag/cats" to LinkTarget.Web("https://www.youtube.com/hashtag/cats"),
            "https://notyoutube.com/watch?v=$here" to LinkTarget.Web("https://notyoutube.com/watch?v=$here"),
            "javascript:alert(1)" to null,
            "intent://scan/#Intent;end" to null,
        )
        for ((href, target) in cases) assertEquals(href, target, linkTarget(href, here))
    }

    @Test
    fun sharedAddressesAreUnderstood() {
        val id = "9bBRJM7ZaaU"
        val broadcast = PlayTarget.TwitchBroadcast("123456")
        val cases = mapOf(
            "https://youtu.be/$id?si=abc&t=1m30s" to video(90),
            "http://m.youtube.com/watch?v=$id&list=PL_1-a&t=1h2m3s" to video(3723, "PL_1-a"),
            "https://music.youtube.com/watch?v=$id" to video(),
            "https://www.youtube.com/live/$id?t=junk" to video(),
            "https://www.youtube-nocookie.com/embed/$id?start=7" to video(7),
            "https://www.youtube.com/v/$id" to video(),
            "https://www.youtube.com/clip/Ugkx_1-a" to LinkTarget.Clip("Ugkx_1-a"),
            "https://www.youtube.com/results?search_query=two+cats" to LinkTarget.Search("two cats"),
            "https://www.youtube.com/@Some.One/videos" to LinkTarget.NamedChannel("@/Some.One"),
            "https://www.youtube.com/@%E7%8C%AB" to LinkTarget.NamedChannel("@/猫"),
            "https://www.youtube.com/c/SomeOne" to LinkTarget.NamedChannel("c/SomeOne"),
            "https://www.youtube.com/user/SomeOne" to LinkTarget.NamedChannel("user/SomeOne"),
            "https://www.twitch.tv/Some_One?sr=a" to LinkTarget.Play(PlayTarget.TwitchChannel("some_one")),
            "https://m.twitch.tv/some_one/videos" to LinkTarget.Play(PlayTarget.TwitchChannel("some_one")),
            "https://www.twitch.tv/videos/123456?t=0h1m5s" to LinkTarget.Play(broadcast, 65),
            "https://www.twitch.tv/some_one/video/123456" to LinkTarget.Play(broadcast),
        )
        for ((address, target) in cases) assertEquals(address, target, linkTarget(address))
    }

    @Test
    fun otherPagesStayOnTheWeb() {
        val addresses = listOf(
            "https://www.youtube.com/",
            "https://www.youtube.com/@a%2F..%2Fx",
            "https://www.youtube.com/@a%3Fb",
            "https://www.youtube.com/c/",
            "https://www.youtube.com/channel/..%2Fx",
            "https://www.youtube.com/watch",
            "https://youtu.be/",
            "https://www.twitch.tv/",
            "https://www.twitch.tv/activate",
            "https://www.twitch.tv/videos/abc",
            "https://www.twitch.tv/some_one/clip/Some-Clip",
            "https://clips.twitch.tv/SomeClip",
        )
        for (address in addresses) assertEquals(LinkTarget.Web(address), linkTarget(address))
    }

    @Test
    fun theAddressIsFoundInWhatWasShared() {
        assertEquals("https://youtu.be/a?t=1", addressIn("Watch \"this\"\nhttps://youtu.be/a?t=1 now"))
        assertEquals(null, addressIn("no address"))
    }

    @Test
    fun timesAreFoundInText() {
        val text = "0:05 start, 12:34 middle, 1:02:03 end; not 12:75, 1:2, 10:20:30:40 or 1.2:33"
        assertEquals(listOf(5L, 754L, 3723L), timesIn(text).map { it.second })
        assertEquals("0:05", text.substring(timesIn(text).first().first))
    }
}
