package app.renard.data

import app.renard.data.api.ApiException
import app.renard.data.api.BroadcastPage
import app.renard.data.api.FollowedChannel
import app.renard.data.api.LinkStart
import app.renard.data.api.LinkState
import app.renard.data.api.TwitchSessionStatus
import app.renard.data.api.TwitchStream

/** Twitch channels, and the user's own Twitch account. */
class TwitchRepository(private val accounts: AccountRepository) {
    /** What [login] streams now; null if nothing. */
    suspend fun stream(session: StoredSession, login: String): TwitchStream? = try {
        accounts.call(session) { twitchStream(it, login) }
    } catch (error: ApiException.Refused) {
        if (error.code == "offline") null else throw error
    }

    suspend fun broadcasts(session: StoredSession, login: String, next: String?): Page {
        val page = accounts.call(session) { broadcasts(it, login, next) }
        return Page(page.items.map { it.toCard() }, page.nextCursor)
    }

    /** The user's follow of [login]; null if they do not follow it. */
    suspend fun followed(session: StoredSession, login: String): FollowedChannel? =
        accounts.call(session) { followedChannels(it) }
            .find { it.service == "twitch" && it.handle.equals(login, ignoreCase = true) }

    /** Tells whether there is such a channel. */
    suspend fun follow(session: StoredSession, login: String): Boolean =
        accounts.call(session) { followOnTwitch(it, login) }.notFound.isEmpty()

    suspend fun unfollow(session: StoredSession, id: String) = accounts.call(session) { unfollowOnTwitch(it, id) }

    /** Asks Twitch for a code that links the user's account. */
    suspend fun startLink(session: StoredSession): LinkStart = accounts.call(session) { startTwitchLink(it) }

    /** Whether the user has entered the code; null if asked too early. */
    suspend fun link(session: StoredSession, id: String): LinkState? = try {
        accounts.call(session) { twitchLink(it, id) }
    } catch (error: ApiException.Refused) {
        if (error.status == TOO_EARLY) null else throw error
    }

    suspend fun unlink(session: StoredSession) = accounts.call(session) { unlinkTwitch(it) }

    /** Saves the token for ad-free viewing once Twitch accepts it. */
    suspend fun saveToken(session: StoredSession, token: String): TwitchSessionStatus =
        accounts.call(session) { saveTwitchToken(it, token) }

    suspend fun removeToken(session: StoredSession) = accounts.call(session) { removeTwitchToken(it) }

    private companion object {
        const val TOO_EARLY = 429
    }
}

/** The login in what the user typed: a name, `@name` or a twitch.tv link. */
fun twitchLogin(input: String): String? =
    input.trim().substringAfter("twitch.tv/").substringBefore('?').trim('/', '@').lowercase().takeIf(LOGIN::matches)

private val LOGIN = Regex("[a-z0-9_]{1,25}")

private fun BroadcastPage.Item.toCard() = Card.Video(
    key = id,
    title = title.orEmpty(),
    thumbnail = (thumbnails.sortedBy { it.width }.firstOrNull { it.width >= CARD_PIXELS } ?: thumbnails.lastOrNull())?.url,
    channel = null,
    status = Card.Status.VIDEO,
    duration = lengthSeconds,
    views = viewCount,
    viewers = null,
    time = createdAt,
    timeText = null,
    membersOnly = false,
    target = PlayTarget.TwitchBroadcast(id),
)

/** Wide enough for a card on most phones. */
private const val CARD_PIXELS = 640
