package app.renard.download

import app.renard.data.api.DownloadFormats
import app.renard.data.api.Watch
import java.io.File
import kotlinx.serialization.Serializable

/** A video kept on this device, or on its way here. */
@Serializable
data class Download(
    /** As the server described it, to show it without a network. */
    val video: Watch,
    /** The picture; null if only the sound was wanted. */
    val picture: DownloadFormats.Format?,
    val sound: DownloadFormats.Format,
    val status: Status = Status.WAITING,
    /** Attempts in a row that brought nothing. */
    val vain: Int = 0,
) {
    enum class Status { WAITING, DONE, FAILED }

    val id: String get() = video.id

    /** Bytes. */
    val size: Long get() = sound.size + (picture?.size ?: 0)
}

/** The files of a finished download. */
data class LocalFiles(
    /** Null if there is only sound. */
    val picture: File?,
    val sound: File,
)

/** A choice for the user: a quality, or only the sound. */
data class Choice(val picture: DownloadFormats.Format?, val sound: DownloadFormats.Format) {
    val size: Long get() = sound.size + (picture?.size ?: 0)
}

/** One choice per quality, the best first; empty if nothing can be downloaded. */
fun DownloadFormats.choices(): List<Choice> {
    val sound = audio ?: return emptyList()
    val pictures = video.filter { it.height != null }
        .groupBy { it.height to (it.fps ?: 0) }
        .values.map { same -> same.minBy { rank(it.mimeType) } }
        .sortedWith(compareByDescending<DownloadFormats.Format> { it.height }.thenByDescending { it.fps })
    return pictures.map { Choice(it, sound) } + Choice(null, sound)
}

/** Every phone plays H.264; VP9 is more common than AV1, HDR rarest. */
private fun rank(mimeType: String): Int = CODECS.indexOfFirst { it in mimeType }.let { if (it < 0) CODECS.size else it }

private val CODECS = listOf("avc1", "vp9", "vp09.00", "av01")
