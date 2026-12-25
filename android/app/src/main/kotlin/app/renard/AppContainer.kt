package app.renard

import android.Manifest
import android.content.Context
import android.content.pm.PackageManager
import android.os.Build
import androidx.datastore.core.DataStore
import androidx.datastore.preferences.core.Preferences
import androidx.datastore.preferences.preferencesDataStore
import app.renard.data.AccountRepository
import app.renard.data.BrowseRepository
import app.renard.data.ChatRepository
import app.renard.data.DataStoreSessionStore
import app.renard.data.FeedRepository
import app.renard.data.KeystoreCipher
import app.renard.data.LibraryRepository
import app.renard.data.NewsRepository
import app.renard.data.SettingsRepository
import app.renard.data.TwitchRepository
import app.renard.data.WatchRepository
import app.renard.data.api.LocalNetworkGuard
import app.renard.data.api.RenardApi
import app.renard.data.cache.FeedCache
import app.renard.download.DownloadWorker
import app.renard.download.Downloads
import app.renard.notify.NewsWorker
import app.renard.notify.Notifier
import app.renard.player.Playback
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.withContext
import okhttp3.OkHttpClient

private val Context.newsData: DataStore<Preferences> by preferencesDataStore("news")

/** The app's dependencies, wired by hand. */
class AppContainer(context: Context) {
    val http: OkHttpClient = OkHttpClient.Builder()
        .addInterceptor(LocalNetworkGuard { context.mayUseLocalNetwork() })
        .build()
    private val api = RenardApi(http)
    private val sessions = DataStoreSessionStore(context.applicationContext, KeystoreCipher())

    private val cache = FeedCache.open(context.applicationContext)

    val accounts = AccountRepository(api, sessions, deviceName(), ::forgetAccount)
    val feed = FeedRepository(accounts, cache.dao())
    val browse = BrowseRepository(accounts)
    val downloads = Downloads(
        context.filesDir.resolve("downloads"),
        accounts,
        CoroutineScope(SupervisorJob() + Dispatchers.Default),
        schedule = { DownloadWorker.schedule(context.applicationContext, it) },
    )
    val watch = WatchRepository(accounts, cache.progress(), downloads)
    val twitch = TwitchRepository(accounts)
    val chats = ChatRepository(accounts)
    val library = LibraryRepository(accounts)
    val notifier = Notifier(context.applicationContext)
    val news = NewsRepository(accounts, context.applicationContext.newsData) {
        NewsWorker.schedule(context.applicationContext, it)
    }
    val settings = SettingsRepository(context.applicationContext, accounts)
    val playback = Playback(context.applicationContext, http, watch, library, settings)

    private suspend fun forgetAccount() {
        withContext(Dispatchers.Main) { playback.discard() }
        cache.dao().clear()
        cache.progress().clear()
        settings.forgetAccount()
        news.forgetAccount()
        notifier.clear()
        downloads.forgetAccount()
    }
}

/** Before Android 17 every app with internet access may. */
private fun Context.mayUseLocalNetwork(): Boolean =
    Build.VERSION.SDK_INT < Build.VERSION_CODES.CINNAMON_BUN ||
        checkSelfPermission(Manifest.permission.ACCESS_LOCAL_NETWORK) == PackageManager.PERMISSION_GRANTED

/** The name this device gets in the user's session list. */
private fun deviceName(): String {
    val maker = Build.MANUFACTURER.replaceFirstChar(Char::uppercase)
    val name = if (Build.MODEL.startsWith(maker, ignoreCase = true)) Build.MODEL else "$maker ${Build.MODEL}"
    return name.trim().take(MAX_DEVICE_NAME).ifBlank { "Android" }
}

private const val MAX_DEVICE_NAME = 64
