package app.renard.data.api

import kotlinx.serialization.Serializable

/** What can be downloaded of a video. */
@Serializable
data class DownloadFormats(
    /** Without sound. */
    val video: List<Format>,
    val audio: Format?,
) {
    @Serializable
    data class Format(
        val itag: Int,
        /** With the codec. */
        val mimeType: String,
        /** Bytes. */
        val size: Long,
        /** Pixels. */
        val height: Int? = null,
        val fps: Int? = null,
    )
}
