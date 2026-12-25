package app.renard.data

import android.content.Context
import androidx.datastore.core.DataStore
import androidx.datastore.preferences.core.Preferences
import androidx.datastore.preferences.core.booleanPreferencesKey
import androidx.datastore.preferences.core.edit
import androidx.datastore.preferences.core.stringPreferencesKey
import androidx.datastore.preferences.preferencesDataStore
import app.renard.data.api.ApiException
import app.renard.data.api.Prefs
import app.renard.data.api.RenardApi
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.stateIn
import kotlinx.serialization.SerializationException
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive

/** What to do about a kind of SponsorBlock segment, as in the web player. */
enum class SkipMode { AUTO, ASK, OFF }

/** The web player's defaults. */
val DEFAULT_SKIP_MODES: Map<String, SkipMode> = mapOf(
    "sponsor" to SkipMode.AUTO,
    "selfpromo" to SkipMode.ASK,
    "interaction" to SkipMode.ASK,
    "intro" to SkipMode.ASK,
    "outro" to SkipMode.ASK,
    "preview" to SkipMode.ASK,
    "music_offtopic" to SkipMode.ASK,
    "filler" to SkipMode.OFF,
)

private val Context.settingsData: DataStore<Preferences> by preferencesDataStore("settings")

/**
 * The user's preferences on the server, with the last known ones kept here
 * for a start without network, and the settings of this device.
 */
class SettingsRepository(context: Context, private val accounts: AccountRepository) {
    private val data = context.settingsData
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)

    /** Null until read from storage; no screen is shown before that. */
    val prefs: StateFlow<Prefs?> = data.data.map { it[PREFS]?.let(::parse) ?: Prefs() }
        .stateIn(scope, SharingStarted.Eagerly, null)

    val skipModes: StateFlow<Map<String, SkipMode>> = data.data.map(::skipModes)
        .stateIn(scope, SharingStarted.Eagerly, DEFAULT_SKIP_MODES)

    /** Whether to play the sound without the picture. */
    val audioOnly: StateFlow<Boolean> = data.data.map { it[AUDIO_ONLY] == true }
        .stateIn(scope, SharingStarted.Eagerly, false)

    /** Gets the preferences, which the web UI may have changed. */
    suspend fun refresh(session: StoredSession) = try {
        keep(accounts.call(session) { prefs(it) })
    } catch (_: ApiException) {
        // The last known ones stay.
    }

    suspend fun change(session: StoredSession, name: String, value: JsonPrimitive) =
        keep(accounts.call(session) { changePrefs(it, JsonObject(mapOf(name to value))) })

    suspend fun setSkipMode(category: String, mode: SkipMode) {
        data.edit { it[skipKey(category)] = mode.name }
    }

    suspend fun setAudioOnly(on: Boolean) {
        data.edit { it[AUDIO_ONLY] = on }
    }

    /** Drops what belongs to the account; the device's settings stay. */
    suspend fun forgetAccount() {
        data.edit { it.remove(PREFS) }
    }

    private suspend fun keep(prefs: Prefs) {
        data.edit { it[PREFS] = RenardApi.json.encodeToString(Prefs.serializer(), prefs) }
    }

    private companion object {
        val PREFS = stringPreferencesKey("prefs")
        val AUDIO_ONLY = booleanPreferencesKey("audio_only")

        fun skipKey(category: String) = stringPreferencesKey("skip_$category")

        fun skipModes(stored: Preferences) = DEFAULT_SKIP_MODES.mapValues { (category, default) ->
            SkipMode.entries.find { it.name == stored[skipKey(category)] } ?: default
        }

        fun parse(text: String): Prefs? = try {
            RenardApi.json.decodeFromString(Prefs.serializer(), text)
        } catch (_: SerializationException) {
            null
        }
    }
}
