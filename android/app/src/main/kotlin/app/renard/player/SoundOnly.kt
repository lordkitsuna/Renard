package app.renard.player

import android.net.Uri
import androidx.annotation.OptIn
import androidx.media3.common.MimeTypes
import androidx.media3.common.StreamKey
import androidx.media3.common.util.UnstableApi
import androidx.media3.exoplayer.hls.playlist.DefaultHlsPlaylistParserFactory
import androidx.media3.exoplayer.hls.playlist.HlsMediaPlaylist
import androidx.media3.exoplayer.hls.playlist.HlsMultivariantPlaylist
import androidx.media3.exoplayer.hls.playlist.HlsPlaylist
import androidx.media3.exoplayer.hls.playlist.HlsPlaylistParserFactory
import androidx.media3.exoplayer.upstream.ParsingLoadable
import java.io.InputStream

/**
 * Leaves only the streams without a picture in an HLS playlist, if it has
 * any. Twitch puts picture and sound into the same files, so not showing the
 * picture would still load it; its `audio_only` stream has the sound alone.
 */
@OptIn(UnstableApi::class)
class SoundOnlyPlaylists : HlsPlaylistParserFactory {
    private val usual = DefaultHlsPlaylistParserFactory()

    override fun createPlaylistParser(): ParsingLoadable.Parser<HlsPlaylist> = SoundOnly(usual.createPlaylistParser())

    override fun createPlaylistParser(all: HlsMultivariantPlaylist, previous: HlsMediaPlaylist?) =
        usual.createPlaylistParser(all, previous)

    private class SoundOnly(private val usual: ParsingLoadable.Parser<HlsPlaylist>) : ParsingLoadable.Parser<HlsPlaylist> {
        override fun parse(uri: Uri, inputStream: InputStream): HlsPlaylist {
            val playlist = usual.parse(uri, inputStream)
            if (playlist !is HlsMultivariantPlaylist) return playlist
            val sound = playlist.variants.indices.filter { isSoundOnly(playlist.variants[it].format.codecs) }
            if (sound.isEmpty()) return playlist
            return playlist.copy(sound.map { StreamKey(HlsMultivariantPlaylist.GROUP_INDEX_VARIANT, it) })
        }
    }
}

/** Whether a stream of these [codecs], as a playlist lists them, has sound and no picture. */
@OptIn(UnstableApi::class)
internal fun isSoundOnly(codecs: String?): Boolean {
    val types = codecs.orEmpty().split(",").map { MimeTypes.getMediaMimeType(it.trim()) }
    return types.any(MimeTypes::isAudio) && types.none(MimeTypes::isVideo)
}
