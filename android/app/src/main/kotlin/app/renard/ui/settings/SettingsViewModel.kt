package app.renard.ui.settings

import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import app.renard.data.SettingsRepository
import app.renard.data.SkipMode
import app.renard.data.StoredSession
import app.renard.data.api.ApiException
import app.renard.data.api.Prefs
import app.renard.ui.ErrorText
import app.renard.ui.toErrorText
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import kotlinx.serialization.json.JsonPrimitive

class SettingsViewModel(private val settings: SettingsRepository, private val session: StoredSession) : ViewModel() {
    val prefs: StateFlow<Prefs?> = settings.prefs
    val skipModes: StateFlow<Map<String, SkipMode>> = settings.skipModes

    private val mutableProblem = MutableStateFlow<ErrorText?>(null)

    /** Why the last change was not saved. */
    val problem: StateFlow<ErrorText?> = mutableProblem.asStateFlow()

    init {
        refresh()
    }

    fun refresh() {
        mutableProblem.value = null
        viewModelScope.launch { settings.refresh(session) }
    }

    fun setAutoplay(on: Boolean) = change("autoplayNext", JsonPrimitive(on))

    fun setHideWatched(on: Boolean) = change("feedHideWatched", JsonPrimitive(on))

    /** Null is automatic. */
    fun setQuality(height: Int?) =
        change("quality", if (height == null) JsonPrimitive("auto") else JsonPrimitive(height))

    fun setTheme(theme: String) = change("theme", JsonPrimitive(theme))

    fun setSkipMode(category: String, mode: SkipMode) {
        viewModelScope.launch { settings.setSkipMode(category, mode) }
    }

    private fun change(name: String, value: JsonPrimitive) {
        viewModelScope.launch {
            mutableProblem.value = try {
                settings.change(session, name, value)
                null
            } catch (error: ApiException) {
                error.toErrorText()
            }
        }
    }
}
