package app.renard.data

import org.junit.Assert.assertEquals
import org.junit.Test

class LinkTargetTest {
    @Test
    fun linksOpenWhereTheyBelong() {
        val here = "dQw4w9WgXcQ"
        val channel = "UCXuqSBlHAE6Xw-yeJA0Tunw"
        val cases = mapOf(
            "https://www.youtube.com/watch?v=$here&t=75" to LinkTarget.Moment(75),
            "https://youtu.be/$here?t=75s" to LinkTarget.Moment(75),
            "https://www.youtube.com/watch?v=9bBRJM7ZaaU&t=5" to LinkTarget.Video("9bBRJM7ZaaU"),
            "https://www.youtube.com/shorts/9bBRJM7ZaaU" to LinkTarget.Video("9bBRJM7ZaaU"),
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
    fun timesAreFoundInText() {
        val text = "0:05 start, 12:34 middle, 1:02:03 end; not 12:75, 1:2, 10:20:30:40 or 1.2:33"
        assertEquals(listOf(5L, 754L, 3723L), timesIn(text).map { it.second })
        assertEquals("0:05", text.substring(timesIn(text).first().first))
    }
}
