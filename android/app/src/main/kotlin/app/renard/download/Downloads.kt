package app.renard.download

import android.annotation.SuppressLint
import app.renard.data.AccountRepository
import app.renard.data.StoredSession
import app.renard.data.api.ApiException
import app.renard.data.api.DownloadFormats
import app.renard.data.api.RenardApi
import app.renard.data.api.Watch
import java.io.File
import java.io.IOException
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.async
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.serialization.SerializationException

/**
 * The videos kept on this device, each in a folder of [root] named after its
 * id. A [DownloadWorker] brings them here one after another.
 */
class Downloads(
    private val root: File,
    private val accounts: AccountRepository,
    scope: CoroutineScope,
    private val schedule: (Schedule) -> Unit,
    private val io: CoroutineDispatcher = Dispatchers.IO,
) {
    /** What the worker shall do. */
    enum class Schedule {
        /** Start at once, also if it waits to try something again. */
        NOW,

        /** Look at the list again after what it transfers now. */
        AFTER,
        NEVER,
    }

    private val mutableAll = MutableStateFlow<List<Download>?>(null)

    /** The last added first; null until read from storage. */
    val all: StateFlow<List<Download>?> = mutableAll.asStateFlow()

    private val mutableReceived = MutableStateFlow<Pair<String, Long>?>(null)

    /** The id that is on its way now, and how many bytes of it are here. */
    val received: StateFlow<Pair<String, Long>?> = mutableReceived.asStateFlow()

    /** For the list and the folders. */
    private val changing = Mutex()

    @Volatile
    private var transfer: Pair<String, Job>? = null

    init {
        scope.launch(io) { changing.withLock { mutableAll.value = read() } }
    }

    suspend fun formats(session: StoredSession, id: String): DownloadFormats =
        accounts.call(session) { downloadFormats(it, id) }

    /** Whether there is room for [choice]. */
    // Counting other apps' caches as room would make Android clear them.
    @SuppressLint("UsableSpace")
    suspend fun fits(choice: Choice): Boolean = withContext(io) {
        root.mkdirs()
        root.usableSpace > choice.size + SPARE_BYTES
    }

    /** Downloads [video], instead of what there may be of it. */
    suspend fun add(video: Watch, choice: Choice) {
        remove(video.id)
        put(Download(video, choice.picture, choice.sound))
        start()
    }

    /** Tries a failed download again; what arrived is kept if it still fits. */
    suspend fun retry(session: StoredSession, id: String) {
        val failed = find(id) ?: return
        val now = formats(session, id)
        val picture = failed.picture?.let { old -> now.video.find { it.itag == old.itag } ?: return }
        val sound = now.audio ?: return
        val files = files(failed)
        withContext(io) {
            if (picture?.size != failed.picture?.size) files.picture?.delete()
            if (sound != failed.sound) files.sound.delete()
        }
        put(Download(failed.video, picture, sound))
        start()
    }

    private fun start() = schedule(if (transfer == null) Schedule.NOW else Schedule.AFTER)

    suspend fun remove(id: String) {
        transfer?.takeIf { it.first == id }?.second?.cancel()
        change { list ->
            folder(id).deleteRecursively()
            list.filter { it.id != id }
        }
    }

    /** The finished download of the video. */
    suspend fun finished(id: String): Download? = find(id)?.takeIf { it.status == Download.Status.DONE }

    fun files(download: Download): LocalFiles {
        val folder = folder(download.id)
        return LocalFiles(download.picture?.let { folder.resolve(PICTURE) }, folder.resolve(SOUND))
    }

    /** The still picture of the video, if it could be had. */
    fun thumbnail(id: String): File = folder(id).resolve(THUMBNAIL)

    /** Where the user stopped, in seconds, for a start without a network. */
    suspend fun position(id: String): Long? = withContext(io) {
        try {
            folder(id).resolve(POSITION).readText().toLongOrNull()
        } catch (_: IOException) {
            null
        }
    }

    suspend fun remember(id: String, position: Long) {
        if (finished(id) == null) return
        withContext(io) {
            try {
                folder(id).resolve(POSITION).writeText("$position")
            } catch (_: IOException) {
                // Removed just now, or no room: it starts elsewhere then.
            }
        }
    }

    /** Works off the list; false if the rest should be tried again later. */
    suspend fun work(session: StoredSession): Boolean {
        while (true) {
            val next = loaded().lastOrNull { it.status == Download.Status.WAITING } ?: return true
            if (!bring(session, next)) return false
        }
    }

    /** The account is gone, and with it what it could watch. */
    suspend fun forgetAccount() {
        // The worker itself may have learned it, and is stopped by this.
        withContext(NonCancellable) {
            change { list ->
                for (download in list) folder(download.id).deleteRecursively()
                emptyList()
            }
        }
        transfer?.second?.cancel()
        schedule(Schedule.NEVER)
    }

    /** Transfers what is missing; false if it should be tried again later. */
    private suspend fun bring(session: StoredSession, download: Download): Boolean = coroutineScope {
        val before = arrived(download)
        val job = async { fetch(session, download) }
        transfer = download.id to job
        try {
            job.join()
        } finally {
            transfer = null
            mutableReceived.value = null
        }
        // Removed meanwhile.
        if (job.isCancelled) return@coroutineScope true
        val error = job.await()
        val vain = if (arrived(download) > before) 0 else download.vain + 1
        when {
            error == null -> update(download.id) { it.copy(status = Download.Status.DONE) }
            error.isFinal() || vain >= MOST_VAIN -> update(download.id) { it.copy(status = Download.Status.FAILED) }
            else -> {
                update(download.id) { it.copy(vain = vain) }
                return@coroutineScope false
            }
        }
        true
    }

    private suspend fun fetch(session: StoredSession, download: Download): ApiException? = try {
        val folder = folder(download.id)
        val path = "x/download/${download.id}"
        fetchThumbnail(session, download)
        var done = 0L
        val parts = listOfNotNull(
            download.picture?.let { Triple("$path/video", it, folder.resolve(PICTURE)) },
            Triple("$path/audio", download.sound, folder.resolve(SOUND)),
        )
        for ((route, format, file) in parts) {
            accounts.call(session) {
                download(it, route, format, file) { bytes -> mutableReceived.value = download.id to done + bytes }
            }
            done += format.size
        }
        null
    } catch (error: ApiException) {
        error
    }

    /** The download is of use without it. */
    private suspend fun fetchThumbnail(session: StoredSession, download: Download) {
        val address = download.video.thumbnail ?: return
        val file = thumbnail(download.id)
        try {
            if (!file.exists()) accounts.call(session) { picture(address, file) }
        } catch (_: ApiException) {
            // The next attempt gets it, if there is one.
        }
    }

    /** Whether asking again gives the same answer. */
    private fun ApiException.isFinal(): Boolean = when (this) {
        is ApiException.Refused -> status in 400..499 && status != TOO_MANY_REQUESTS
        is ApiException.NotRenard -> true
        is ApiException.Unreachable, is ApiException.LocalNetworkBlocked -> false
    }

    /** The bytes that are here. */
    private suspend fun arrived(download: Download): Long = withContext(io) {
        val files = files(download)
        files.sound.length() + (files.picture?.length() ?: 0)
    }

    private suspend fun loaded(): List<Download> = all.filterNotNull().first()

    private suspend fun find(id: String): Download? = loaded().find { it.id == id }

    private suspend fun put(download: Download) = change { list ->
        store(download)
        if (list.any { it.id == download.id }) {
            list.map { if (it.id == download.id) download else it }
        } else {
            listOf(download) + list
        }
    }

    private suspend fun update(id: String, change: (Download) -> Download) = change { list ->
        list.map { if (it.id == id) change(it).also(::store) else it }
    }

    private suspend fun change(change: (List<Download>) -> List<Download>) {
        loaded()
        withContext(io) { changing.withLock { mutableAll.value = change(mutableAll.value.orEmpty()) } }
    }

    private fun folder(id: String) = root.resolve(id)

    private fun store(download: Download) {
        val folder = folder(download.id).apply { mkdirs() }
        folder.resolve(ADDED).createNewFile()
        // A half-written description would lose the download.
        val new = folder.resolve("$ABOUT.new")
        new.writeText(RenardApi.json.encodeToString(Download.serializer(), download))
        new.renameTo(folder.resolve(ABOUT))
    }

    private fun read(): List<Download> = root.listFiles().orEmpty()
        .sortedByDescending { it.resolve(ADDED).lastModified() }
        .mapNotNull { folder ->
            val download = try {
                RenardApi.json.decodeFromString(Download.serializer(), folder.resolve(ABOUT).readText())
            } catch (_: IOException) {
                null
            } catch (_: SerializationException) {
                null
            }
            // Nothing could show it or remove it any more.
            if (download == null) folder.deleteRecursively()
            download
        }

    private companion object {
        const val ABOUT = "about.json"
        const val ADDED = "added"
        const val PICTURE = "picture"
        const val SOUND = "sound"
        const val THUMBNAIL = "thumbnail"
        const val POSITION = "position"

        const val TOO_MANY_REQUESTS = 429

        /** Left free for the rest of the device. */
        const val SPARE_BYTES = 100_000_000L

        /** After this many attempts without a byte the user has to decide. */
        const val MOST_VAIN = 6
    }
}
