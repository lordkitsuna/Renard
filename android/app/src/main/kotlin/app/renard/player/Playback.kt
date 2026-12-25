package app.renard.player

import android.content.Context
import android.content.Intent
import androidx.annotation.MainThread
import androidx.annotation.OptIn
import androidx.core.net.toUri
import androidx.media3.common.AudioAttributes
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.common.MediaMetadata
import androidx.media3.common.MimeTypes
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.common.util.UnstableApi
import androidx.media3.datasource.okhttp.OkHttpDataSource
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.source.DefaultMediaSourceFactory
import app.renard.data.LibraryRepository
import app.renard.data.PlayTarget
import app.renard.data.Queue
import app.renard.data.SettingsRepository
import app.renard.data.StoredSession
import app.renard.data.WatchRepository
import app.renard.data.api.ApiException
import app.renard.data.api.Prefs
import app.renard.data.api.RenardApi
import app.renard.data.api.Watch
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import okhttp3.OkHttpClient

/** What the player holds. */
data class NowPlaying(
    val session: StoredSession,
    val program: Program,
    /** The playlist it was started from. */
    val queue: Queue? = null,
    val playing: Boolean = false,
    /** A segment the user may skip. */
    val offer: SkipSegment? = null,
    val failed: Boolean = false,
) {
    /** The YouTube video, if it is one. */
    val video: Watch?
        get() = (program as? Program.Video)?.video
}

/** The app's one player: it outlives the screens. For the main thread. */
@MainThread
@OptIn(UnstableApi::class)
class Playback(
    private val context: Context,
    http: OkHttpClient,
    private val watch: WatchRepository,
    private val library: LibraryRepository,
    private val settings: SettingsRepository,
) {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private val auth = ServerAuth()
    private val client = http.newBuilder()
        .addInterceptor(auth)
        // Never from https to http.
        .followSslRedirects(false)
        // The first answer about a stream waits for YouTube.
        .readTimeout(RenardApi.PATIENT_TIMEOUT_SECONDS, TimeUnit.SECONDS)
        .build()

    private val mutableNow = MutableStateFlow<NowPlaying?>(null)
    val now: StateFlow<NowPlaying?> = mutableNow.asStateFlow()

    private val mutableAdvanced = MutableSharedFlow<String>(extraBufferCapacity = 1)

    /** The id of each video that autoplay went on with. */
    val advanced: SharedFlow<String> = mutableAdvanced.asSharedFlow()

    private var skipper = Skipper(emptyList())
    private var triedFallback = false
    private var watching: Job? = null

    val player: ExoPlayer by lazy {
        ExoPlayer.Builder(context)
            .setMediaSourceFactory(DefaultMediaSourceFactory(OkHttpDataSource.Factory(client)))
            .setAudioAttributes(
                AudioAttributes.Builder().setUsage(C.USAGE_MEDIA).setContentType(C.AUDIO_CONTENT_TYPE_MOVIE).build(),
                /* handleAudioFocus = */ true,
            )
            .setHandleAudioBecomingNoisy(true)
            .setWakeMode(C.WAKE_MODE_NETWORK)
            .setSeekBackIncrementMs(SEEK_MS)
            .setSeekForwardIncrementMs(SEEK_MS)
            .build()
            .also { player ->
                player.addListener(Events())
                scope.launch { settings.prefs.filterNotNull().collect { player.follow(it) } }
            }
    }

    /**
     * Plays [program] from where the user stopped, then the rest of [queue].
     * If it already plays it goes on.
     */
    fun play(session: StoredSession, program: Program, queue: Queue? = null) {
        val current = mutableNow.value
        if (current?.program?.target == program.target && !current.failed) {
            if (queue != null) mutableNow.value = current.copy(queue = queue)
            return
        }
        val media = program.media ?: return
        recordProgress()
        auth.credentials = session.credentials
        skipper = Skipper((program as? Program.Video)?.video?.segments.orEmpty(), settings.skipModes.value)
        triedFallback = false
        mutableNow.value = NowPlaying(session, program, queue)
        open(program, media.url, if (queue?.remember == false) 0 else program.start() * MS)
        context.startService(Intent(context, PlaybackService::class.java))
    }

    fun retry() {
        val program = mutableNow.value?.program ?: return
        val media = program.media ?: return
        triedFallback = false
        mutableNow.update { it?.copy(failed = false) }
        open(program, media.url, player.currentPosition)
    }

    fun seekTo(seconds: Double) = player.seekTo((seconds * MS).toLong())

    fun skipOffered() {
        val segment = mutableNow.value?.offer ?: return
        seekTo(segment.end)
    }

    fun stop() {
        recordProgress()
        discard()
    }

    /** Stops without recording: the account is gone. */
    fun discard() {
        if (mutableNow.value == null) return
        mutableNow.value = null
        player.stop()
        player.clearMediaItems()
        auth.credentials = null
        context.stopService(Intent(context, PlaybackService::class.java))
    }

    /** Where [target] is, in seconds; null unless it is what plays. */
    fun positionOf(target: PlayTarget): Long? =
        if (mutableNow.value?.program?.target == target) player.currentPosition / MS else null

    private fun open(program: Program, url: String, positionMs: Long) {
        player.setMediaItem(mediaItem(program, url), if (program.isLive) C.TIME_UNSET else positionMs)
        player.prepare()
        player.play()
    }

    private fun mediaItem(program: Program, url: String): MediaItem {
        val details = MediaMetadata.Builder()
            .setTitle(program.title)
            .setArtist(program.channel)
            .setArtworkUri(program.picture?.toUri())
            .build()
        val captions = (program as? Program.Video)?.video?.subtitles.orEmpty().mapNotNull { track ->
            val address = track.url ?: return@mapNotNull null
            MediaItem.SubtitleConfiguration.Builder(address.toUri())
                .setMimeType(track.mimeType)
                .setLanguage(track.code)
                .setLabel(track.name)
                .build()
        }
        return MediaItem.Builder()
            .setUri(url)
            .setMimeType(if (program.media?.type == "hls") MimeTypes.APPLICATION_M3U8 else MimeTypes.APPLICATION_MPD)
            .setMediaMetadata(details)
            .setSubtitleConfigurations(captions)
            .build()
    }

    /** Skips segments and records progress while the video plays. */
    private suspend fun follow() {
        var ticks = 0
        while (scope.isActive) {
            delay(TICK_MS)
            applySkip()
            if (++ticks % TICKS_PER_RECORD == 0) recordProgress()
        }
    }

    private fun applySkip() {
        val action = skipper.at(player.currentPosition / MS.toDouble())
        if (action is Skipper.Action.Skip) seekTo(action.segment.end)
        val offer = (action as? Skipper.Action.Offer)?.segment
        mutableNow.update { it?.copy(offer = offer) }
    }

    private fun ExoPlayer.follow(prefs: Prefs) {
        trackSelectionParameters = trackSelectionParameters.buildUpon()
            .setMaxVideoSize(Int.MAX_VALUE, prefs.quality ?: Int.MAX_VALUE)
            .setPreferredTextLanguage(prefs.subtitles)
            .build()
    }

    /** Goes on with the next video if the user wants that. */
    private fun advance() {
        val (session, program, queue) = mutableNow.value ?: return
        val ended = (program as? Program.Video)?.video ?: return
        val inQueue = queue?.after(ended.id)
        val next = inQueue ?: ended.upNext ?: return
        if (settings.prefs.value?.autoplayNext != true) return
        scope.launch {
            val video = try {
                watch.load(session, next)
            } catch (_: ApiException) {
                return@launch // The ended video stays.
            }
            val rest = try {
                queue?.takeIf { inQueue != null }?.let { library.extend(session, it, next) }
            } catch (_: ApiException) {
                queue // Ends early.
            }
            // Meanwhile the user may have chosen something else.
            if (mutableNow.value?.video?.id != ended.id || player.playbackState != Player.STATE_ENDED) return@launch
            play(session, Program.Video(video), rest)
            mutableAdvanced.tryEmit(video.id)
        }
    }

    private fun recordProgress() {
        val (session, program, queue) = mutableNow.value ?: return
        if (queue?.remember == false) return
        val position = player.currentPosition / MS
        if (position <= 0) return
        val progress = program.progress(position, System.currentTimeMillis()) ?: return
        scope.launch { watch.record(session, progress) }
    }

    private inner class Events : Player.Listener {
        override fun onIsPlayingChanged(isPlaying: Boolean) {
            mutableNow.update { it?.copy(playing = isPlaying) }
            watching?.cancel()
            if (isPlaying) watching = scope.launch { follow() } else recordProgress()
        }

        override fun onPlaybackStateChanged(playbackState: Int) {
            if (playbackState == Player.STATE_ENDED) advance()
        }

        override fun onPlayerError(error: PlaybackException) {
            val program = mutableNow.value?.program ?: return
            val fallback = program.media?.fallbackUrl
            when {
                error.errorCode == PlaybackException.ERROR_CODE_BEHIND_LIVE_WINDOW -> {
                    player.seekToDefaultPosition()
                    player.prepare()
                }
                fallback != null && !triedFallback -> {
                    triedFallback = true
                    open(program, fallback, player.currentPosition)
                }
                else -> mutableNow.update { it?.copy(failed = true) }
            }
        }
    }

    private companion object {
        const val MS = 1000L
        const val SEEK_MS = 10_000L
        const val TICK_MS = 250L
        const val TICKS_PER_RECORD = 60 // 15 s
    }
}
