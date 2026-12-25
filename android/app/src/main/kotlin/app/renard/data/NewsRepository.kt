package app.renard.data

import androidx.datastore.core.DataStore
import androidx.datastore.preferences.core.Preferences
import androidx.datastore.preferences.core.edit
import androidx.datastore.preferences.core.stringPreferencesKey
import app.renard.data.api.ToldChannels
import kotlinx.coroutines.flow.first

/** New videos and streams of the channels the user wants to be told about. */
class NewsRepository(
    private val accounts: AccountRepository,
    private val data: DataStore<Preferences>,
    /** Told whether there is anything to ask the server for. */
    private val schedule: (Boolean) -> Unit,
) {
    /** What the user chose for the channel. */
    suspend fun channel(session: StoredSession, service: String, id: String): ToldChannels.Channel =
        refresh(session).of(service, id)

    /** Changes one channel and answers how it is then. */
    suspend fun choose(session: StoredSession, channel: ToldChannels.Channel): ToldChannels.Channel {
        val all = accounts.call(session) { tellAbout(it, ToldChannels(listOf(channel))) }
        follow(all)
        return all.of(channel.service, channel.channelId)
    }

    /** Gets the choices, which another device may have changed. */
    suspend fun refresh(session: StoredSession): ToldChannels = accounts.call(session) { toldChannels(it) }.also { follow(it) }

    /**
     * Hands what is new to [show]. Only then it counts as told: rather twice
     * than never. The first time nothing is new yet.
     */
    suspend fun tell(session: StoredSession, show: (List<Card.Video>) -> Unit) {
        val since = data.data.first()[CURSOR]
        val news = accounts.call(session) { news(it, since) }
        show(news.items.map { it.toCard() })
        data.edit { it[CURSOR] = news.cursor }
    }

    /** The account is gone. */
    suspend fun forgetAccount() = follow(ToldChannels(emptyList()))

    private suspend fun follow(chosen: ToldChannels) {
        val any = chosen.channels.isNotEmpty()
        // Whoever turns it on again later does not want to hear of all since.
        if (!any) data.edit { it.remove(CURSOR) }
        schedule(any)
    }

    private fun ToldChannels.of(service: String, id: String) =
        channels.find { it.service == service && it.channelId == id }
            ?: ToldChannels.Channel(service, id, uploads = false, live = false)

    private companion object {
        val CURSOR = stringPreferencesKey("cursor")
    }
}
