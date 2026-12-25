package app.renard.chat

import app.renard.data.api.ApiException
import app.renard.data.api.ChatEvent
import kotlin.time.Duration
import kotlin.time.Duration.Companion.seconds
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

data class ChatState(val log: ChatLog = ChatLog(), val status: Status = Status.LOADING) {
    enum class Status {
        LOADING,
        READY,

        /** The connection was lost; it is tried again. */
        WAITING,

        /** There is no such chat. */
        GONE,
    }
}

/** A chat to look at. It costs nothing while it is stopped. */
abstract class Chat(private val scope: CoroutineScope) {
    protected val mutableState = MutableStateFlow(ChatState())
    val state: StateFlow<ChatState> = mutableState.asStateFlow()
    private var job: Job? = null

    fun start() {
        if (job?.isActive != true) job = scope.launch { run() }
    }

    fun stop() {
        job?.cancel()
    }

    protected abstract suspend fun run()

    protected fun became(status: ChatState.Status) = mutableState.update { it.copy(status = status) }
}

/** A chat as it happens; [open] connects to it. */
class LiveChat(scope: CoroutineScope, private val open: () -> Flow<ChatEvent>) : Chat(scope) {
    override suspend fun run() {
        var wait = FIRST_WAIT
        while (true) {
            try {
                open().collect { event ->
                    wait = FIRST_WAIT
                    mutableState.update { it.copy(log = it.log + event, status = statusAfter(event)) }
                }
            } catch (error: ApiException) {
                if (error.isFinal()) return became(ChatState.Status.GONE)
            }
            became(ChatState.Status.WAITING)
            delay(wait)
            wait = minOf(wait * 2, LONGEST_WAIT)
        }
    }

    private fun statusAfter(event: ChatEvent) =
        if (event == ChatEvent.Disconnected) ChatState.Status.WAITING else ChatState.Status.READY

    private companion object {
        val FIRST_WAIT: Duration = 1.seconds
        val LONGEST_WAIT: Duration = 30.seconds
    }
}

/** Whether asking again would give the same answer. */
internal fun ApiException.isFinal(): Boolean =
    this is ApiException.NotRenard || (this is ApiException.Refused && status in 400..499 && status != TOO_MANY)

private const val TOO_MANY = 429
