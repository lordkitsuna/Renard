package app.renard

import android.app.Application

/** Holds the objects that live as long as the process. */
class RenardApp : Application() {
    val container: AppContainer by lazy { AppContainer(this) }
}
