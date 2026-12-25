package app.renard.download

import app.renard.data.api.DownloadFormats
import app.renard.data.api.DownloadFormats.Format
import org.junit.Assert.assertEquals
import org.junit.Test

class ChoicesTest {
    private val sound = Format(140, "audio/mp4; codecs=\"mp4a.40.2\"", 10)

    private fun picture(itag: Int, codec: String, height: Int, fps: Int) =
        Format(itag, "video/mp4; codecs=\"$codec\"", 100, height, fps)

    @Test
    fun eachQualityIsOfferedOnceInTheWidestCodec() {
        val formats = DownloadFormats(
            listOf(
                picture(1, "av01.0.08M.08", 1080, 30),
                picture(2, "avc1.640028", 1080, 30),
                picture(3, "vp09.02.51.10", 2160, 60),
                picture(4, "vp9", 2160, 60),
                picture(5, "avc1.64002a", 1080, 60),
                picture(6, "avc1.4d401f", 360, 30),
            ),
            sound,
        )
        assertEquals(listOf(4, 5, 2, 6, null), formats.choices().map { it.picture?.itag })
        assertEquals(listOf(110L, 110L, 110L, 110L, 10L), formats.choices().map { it.size })
    }

    @Test
    fun withoutSoundThereIsNothing() {
        assertEquals(emptyList<Choice>(), DownloadFormats(listOf(picture(1, "avc1", 360, 30)), null).choices())
    }
}
