package app.renard.player

import android.content.Context
import android.content.Intent
import android.os.PowerManager
import android.os.SystemClock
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
import androidx.media3.common.Timeline
import androidx.media3.common.util.UnstableApi
import androidx.media3.datasource.FileDataSource
import androidx.media3.datasource.okhttp.OkHttpDataSource
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.hls.HlsMediaSource
import androidx.media3.exoplayer.source.DefaultMediaSourceFactory
import androidx.media3.exoplayer.source.MediaSource
import androidx.media3.exoplayer.source.MergingMediaSource
import androidx.media3.exoplayer.source.ProgressiveMediaSource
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
import app.renard.data.api.WatchReport
import app.renard.download.LocalFiles
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.channels.BufferOverflow
import kotlinx.coroutines.channels.Channel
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
    /** Why it has not started yet, if YouTube makes it wait. */
    val hold: Hold? = null,
) {
    /** The YouTube video, if it is one. */
    val video: Watch?
        get() = (program as? Program.Video)?.video
}

/** YouTube holds the video back until [until], in `SystemClock.elapsedRealtime`. */
data class Hold(val until: Long, val adBreak: Boolean)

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

    /** What to try if the source in use fails. */
    private var others: List<Source> = emptyList()
    private var watching: Job? = null
    private var waiting: Job? = null

    /** Sent one after the other: the server needs them in order. */
    private val reports = Channel<Pair<StoredSession, WatchReport>>(MAX_REPORTS, BufferOverflow.DROP_OLDEST)
    private val reporter = WatchReporter { report -> mutableNow.value?.let { reports.trySend(it.session to report) } }

    /** What the player was given last. */
    private var opened: Opened? = null

    private var loads = 0
    private val mutableLoading = MutableStateFlow(false)

    /** Whether something is loaded that is to play. */
    val loading: StateFlow<Boolean> = mutableLoading.asStateFlow()

    private val awake = context.getSystemService(PowerManager::class.java)
        .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "renard:loading")

    /** Whether the sound plays without the picture, which is then not loaded. */
    val audioOnly: StateFlow<Boolean> get() = settings.audioOnly

    private val network = OkHttpDataSource.Factory(client)

    val player: ExoPlayer by lazy {
        ExoPlayer.Builder(context)
            .setMediaSourceFactory(DefaultMediaSourceFactory(network))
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
                scope.launch { settings.audioOnly.collect { player.leaveOutPicture(it) } }
            }
    }

    init {
        scope.launch { for ((session, report) in reports) watch.report(session, report) }
    }

    /**
     * Runs [load], which gets something and plays it. The user may leave the
     * app meanwhile: Android then cuts off its network unless the service
     * is in the foreground by that time.
     */
    suspend fun <T> loading(load: suspend () -> T): T {
        loads++
        mutableLoading.value = true
        awake.acquire(LOAD_MS)
        startService()
        try {
            return load()
        } finally {
            if (awake.isHeld) awake.release()
            mutableLoading.value = --loads > 0
        }
    }

    /**
     * Without it Android stops the app in the background, and there is no
     * notification. It ends some time into a pause, so each play starts it.
     */
    private fun startService() {
        try {
            context.startService(Intent(context, PlaybackService::class.java))
        } catch (_: IllegalStateException) {
            // Not allowed from the background; the next play tries again.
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
        val sources = sources(program)
        val first = sources.firstOrNull() ?: return
        recordProgress()
        if (current?.program?.target != program.target) reporter.end(player.playhead())
        auth.credentials = session.credentials
        skipper = Skipper((program as? Program.Video)?.video?.segments.orEmpty(), settings.skipModes.value)
        others = sources.drop(1)
        mutableNow.value = NowPlaying(session, program, queue)
        open(program, first, if (queue?.remember == false) 0 else program.start() * MS)
        startService()
    }

    fun retry() {
        val program = mutableNow.value?.program ?: return
        val sources = sources(program)
        others = sources.drop(1)
        mutableNow.update { it?.copy(failed = false) }
        open(program, sources.first(), player.currentPosition)
    }

    fun seekTo(seconds: Double) = player.seekTo((seconds * MS).toLong())

    fun setAudioOnly(on: Boolean) {
        scope.launch { settings.setAudioOnly(on) }
    }

    fun skipOffered() {
        val segment = mutableNow.value?.offer ?: return
        seekTo(segment.end)
    }

    fun stop() {
        recordProgress()
        reporter.end(player.playhead())
        discard()
    }

    /** Stops without recording: the account is gone. */
    fun discard() {
        if (mutableNow.value == null) return
        stopWaiting()
        mutableNow.value = null
        opened = null
        player.stop()
        player.clearMediaItems()
        auth.credentials = null
        context.stopService(Intent(context, PlaybackService::class.java))
    }

    /** Where [target] is, in seconds; null unless it is what plays. */
    fun positionOf(target: PlayTarget): Long? =
        if (mutableNow.value?.program?.target == target) player.currentPosition / MS else null

    private sealed interface Source {
        data class Device(val files: LocalFiles) : Source

        data class Server(val url: String) : Source
    }

    private data class Opened(val source: Source, val audioOnly: Boolean)

    /** Where the program can be had, the best first. */
    private fun sources(program: Program): List<Source> = listOfNotNull(
        (program as? Program.Video)?.run { files ?: sound?.takeIf { audioOnly.value } }?.let(Source::Device),
        program.media?.url?.let(Source::Server),
        program.media?.fallbackUrl?.let(Source::Server),
    )

    private fun open(program: Program, source: Source, positionMs: Long, play: Boolean = true) {
        val soundOnly = audioOnly.value
        val start = if (program.isLive) C.TIME_UNSET else positionMs
        when (source) {
            is Source.Device -> player.setMediaSource(deviceSource(program, source.files), positionMs)
            is Source.Server -> {
                val item = mediaItem(program, source.url)
                if (soundOnly && program.media?.type == "hls") {
                    val playlists = HlsMediaSource.Factory(network).setPlaylistParserFactory(SoundOnlyPlaylists())
                    player.setMediaSource(playlists.createMediaSource(item), start)
                } else {
                    player.setMediaItem(item, start)
                }
            }
        }
        opened = Opened(source, soundOnly)
        player.prepare()
        player.playWhenReady = play
        stopWaiting()
        if (source is Source.Server && program is Program.Video) {
            waiting = scope.launch { watchHold(program.video.id) }
        }
    }

    /** Until the video starts, asks whether YouTube holds it back. */
    private suspend fun watchHold(videoId: String) {
        val session = mutableNow.value?.session ?: return
        delay(FIRST_HOLD_MS)
        while (true) {
            val answer = watch.hold(session, videoId)
            if (answer != null && answer.holdMs > 0) {
                val hold = Hold(SystemClock.elapsedRealtime() + answer.holdMs, answer.adBreak)
                mutableNow.update { it?.copy(hold = hold) }
            }
            delay(HOLD_MS)
        }
    }

    private fun stopWaiting() {
        waiting?.cancel()
        mutableNow.update { it?.copy(hold = null) }
    }

    private fun details(program: Program) = MediaMetadata.Builder()
        .setTitle(program.title)
        .setArtist(program.channel)
        .setArtworkUri(program.picture?.toUri())
        .build()

    /** Picture and sound are files of their own. */
    private fun deviceSource(program: Program, files: LocalFiles): MediaSource {
        val factory = ProgressiveMediaSource.Factory(FileDataSource.Factory())
        val parts = listOfNotNull(files.picture, files.sound).map { file ->
            factory.createMediaSource(MediaItem.Builder().setUri(file.toUri()).setMediaMetadata(details(program)).build())
        }
        return parts.singleOrNull() ?: MergingMediaSource(*parts.toTypedArray())
    }

    private fun mediaItem(program: Program, url: String): MediaItem {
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
            .setMediaMetadata(details(program))
            .setSubtitleConfigurations(captions)
            .build()
    }

    /** Skips segments and records progress while the video plays. */
    private suspend fun follow() {
        var ticks = 0
        while (scope.isActive) {
            delay(TICK_MS)
            applySkip()
            ticks++
            if (ticks % TICKS_PER_REPORT == 0) reporter.tick(player.playhead())
            if (ticks % TICKS_PER_RECORD == 0) recordProgress()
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

    /** A track left out is not loaded either, where it has files of its own. */
    private fun ExoPlayer.leaveOutPicture(leaveOut: Boolean) {
        trackSelectionParameters = trackSelectionParameters.buildUpon()
            .setTrackTypeDisabled(C.TRACK_TYPE_VIDEO, leaveOut)
            .build()
        val before = opened ?: return
        val now = mutableNow.value ?: return
        if (now.failed || before.audioOnly == leaveOut) return
        opened = before.copy(audioOnly = leaveOut)
        val sources = sources(now.program)
        // Twitch's sound without the picture is another stream.
        if (now.program is Program.Video && sources.first() is Source.Device == before.source is Source.Device) return
        others = sources.drop(1)
        open(now.program, sources.first(), currentPosition, playWhenReady)
    }

    /** Goes on with the next video if the user wants that. */
    private fun advance() {
        val (session, program, queue) = mutableNow.value ?: return
        val ended = (program as? Program.Video)?.video ?: return
        val inQueue = queue?.after(ended.id)
        val next = inQueue ?: ended.upNext ?: return
        if (settings.prefs.value?.autoplayNext != true) return
        scope.launch {
            loading {
                val following = try {
                    watch.load(session, next)
                } catch (_: ApiException) {
                    return@loading // The ended video stays.
                }
                val rest = try {
                    queue?.takeIf { inQueue != null }?.let { library.extend(session, it, next) }
                } catch (_: ApiException) {
                    queue // Ends early.
                }
                // Meanwhile the user may have chosen something else.
                if (mutableNow.value?.video?.id != ended.id || player.playbackState != Player.STATE_ENDED) return@loading
                play(session, following, rest)
                mutableAdvanced.tryEmit(next)
            }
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
            if (isPlaying) {
                mutableNow.value?.video?.let { reporter.play(it.id, player.playhead()) }
                watching = scope.launch { follow() }
            } else {
                recordProgress()
            }
        }

        // Not `isPlaying`: a stall is no pause.
        override fun onPlayWhenReadyChanged(playWhenReady: Boolean, reason: Int) {
            if (playWhenReady) startService() else reporter.pause(player.playhead())
        }

        /** Another app plays its sound for a moment. */
        override fun onPlaybackSuppressionReasonChanged(playbackSuppressionReason: Int) {
            if (playbackSuppressionReason != Player.PLAYBACK_SUPPRESSION_REASON_NONE) reporter.pause(player.playhead())
        }

        override fun onPositionDiscontinuity(oldPosition: Player.PositionInfo, newPosition: Player.PositionInfo, reason: Int) {
            if (reason != Player.DISCONTINUITY_REASON_SEEK) return
            reporter.seek(from = player.playhead(oldPosition.positionMs), to = player.playhead(newPosition.positionMs))
        }

        override fun onPlaybackStateChanged(playbackState: Int) {
            if (playbackState == Player.STATE_READY) stopWaiting()
            if (playbackState != Player.STATE_ENDED) return
            reporter.end(player.playhead())
            advance()
        }

        override fun onPlayerError(error: PlaybackException) {
            val program = mutableNow.value?.program ?: return
            stopWaiting()
            val other = others.firstOrNull()
            when {
                error.errorCode == PlaybackException.ERROR_CODE_BEHIND_LIVE_WINDOW -> {
                    player.seekToDefaultPosition()
                    player.prepare()
                }
                other != null -> {
                    others = others.drop(1)
                    open(program, other, player.currentPosition)
                }
                else -> mutableNow.update { it?.copy(failed = true) }
            }
        }
    }

    /** [position] in seconds; in a live stream it moves on with the window. */
    private fun Player.playhead(position: Long = currentPosition): Double {
        val timeline = currentTimeline
        val start = if (timeline.isEmpty) 0 else timeline.getWindow(currentMediaItemIndex, Timeline.Window()).positionInFirstPeriodMs
        return (start + position) / MS.toDouble()
    }

    private companion object {
        const val MS = 1000L
        const val SEEK_MS = 10_000L
        const val TICK_MS = 250L
        const val TICKS_PER_REPORT = 20 // 5 s
        const val TICKS_PER_RECORD = 60 // 15 s

        /** More are only left without a connection. */
        const val MAX_REPORTS = 16

        /** Longer than any answer is waited for. */
        const val LOAD_MS = 120_000L
        const val FIRST_HOLD_MS = 1000L
        const val HOLD_MS = 2000L
    }
}
