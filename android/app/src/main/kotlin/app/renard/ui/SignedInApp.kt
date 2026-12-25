package app.renard.ui

import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.widget.Toast
import androidx.annotation.DrawableRes
import androidx.annotation.StringRes
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.consumeWindowInsets
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Icon
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.core.net.toUri
import androidx.lifecycle.viewmodel.compose.viewModel
import androidx.navigation.NavController
import androidx.navigation.NavDestination.Companion.hasRoute
import androidx.navigation.NavDestination.Companion.hierarchy
import androidx.navigation.NavGraph.Companion.findStartDestination
import androidx.navigation.compose.NavHost
import androidx.navigation.compose.composable
import androidx.navigation.compose.currentBackStackEntryAsState
import androidx.navigation.compose.rememberNavController
import androidx.navigation.toRoute
import app.renard.AppContainer
import app.renard.R
import app.renard.data.PlayTarget
import app.renard.data.StoredSession
import app.renard.data.api.ApiException
import app.renard.ui.channel.ChannelScreen
import app.renard.ui.channel.ChannelViewModel
import app.renard.ui.common.CardActions
import app.renard.ui.cookies.CookiesScreen
import app.renard.ui.cookies.CookiesViewModel
import app.renard.ui.download.DownloadsViewModel
import app.renard.ui.feed.FeedScreen
import app.renard.ui.feed.FeedViewModel
import app.renard.ui.library.LibraryScreen
import app.renard.ui.library.LibraryViewModel
import app.renard.ui.library.PlaylistScreen
import app.renard.ui.library.PlaylistViewModel
import app.renard.ui.me.MeScreen
import app.renard.ui.me.MeViewModel
import app.renard.ui.search.SearchScreen
import app.renard.ui.search.SearchViewModel
import app.renard.ui.settings.SettingsScreen
import app.renard.ui.settings.SettingsViewModel
import app.renard.ui.twitch.BroadcastScreen
import app.renard.ui.twitch.BroadcastViewModel
import app.renard.ui.twitch.TwitchAccountScreen
import app.renard.ui.twitch.TwitchAccountViewModel
import app.renard.ui.twitch.TwitchChannelScreen
import app.renard.ui.twitch.TwitchChannelViewModel
import app.renard.ui.watch.MiniPlayer
import app.renard.ui.watch.WatchScreen
import app.renard.ui.watch.WatchViewModel
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.serialization.Serializable

@Serializable
private data object FeedRoute

@Serializable
private data object SearchRoute

@Serializable
private data object AccountRoute

@Serializable
private data object SettingsRoute

@Serializable
private data object CookiesRoute

@Serializable
private data object LibraryRoute

@Serializable
private data class PlaylistRoute(val id: String)

@Serializable
private data class ChannelRoute(val id: String)

@Serializable
private data object TwitchAccountRoute

@Serializable
private data class TwitchChannelRoute(val login: String)

@Serializable
private data class BroadcastRoute(val id: String)

@Serializable
private data class WatchRoute(val id: String, val list: String? = null)

private enum class Tab(val route: Any, @param:StringRes val label: Int, @param:DrawableRes val icon: Int) {
    FEED(FeedRoute, R.string.feed, R.drawable.ic_feed),
    SEARCH(SearchRoute, R.string.search, R.drawable.ic_search),
    LIBRARY(LibraryRoute, R.string.library, R.drawable.ic_library),
    ACCOUNT(AccountRoute, R.string.account, R.drawable.ic_account),
}

/** Everything behind the sign-in form; it shows what is [asked] for. */
@Composable
fun SignedInApp(container: AppContainer, session: StoredSession, asked: MutableStateFlow<PlayTarget?>) {
    val navigation = rememberNavController()
    val context = LocalContext.current
    val actions = remember(navigation, context, session) {
        CardActions(
            play = { target -> navigation.navigate(route(target)) },
            openChannel = { id -> navigation.navigate(ChannelRoute(id)) },
            openWeb = context::browse,
            openPlaylist = { id -> navigation.navigate(PlaylistRoute(id)) },
        )
    }
    val watchIn = { id: String, list: String -> navigation.navigate(WatchRoute(id, list)) }
    LaunchedEffect(session) { container.settings.refresh(session) }
    LaunchedEffect(session) {
        try {
            container.news.refresh(session)
        } catch (_: ApiException) {
            // The schedule stays as it is.
        }
    }
    LaunchedEffect(navigation) {
        asked.filterNotNull().collect { target ->
            navigation.navigate(route(target))
            asked.value = null
        }
    }
    LaunchedEffect(navigation) {
        container.playback.advanced.collect { id ->
            // The screen of the ended video goes on with the next one.
            if (navigation.currentDestination?.hasRoute(WatchRoute::class) == true) {
                navigation.navigate(WatchRoute(id)) { popUpTo<WatchRoute> { inclusive = true } }
            }
        }
    }
    val entry by navigation.currentBackStackEntryAsState()
    val watching = PLAYER_ROUTES.any { entry?.destination?.hasRoute(it) == true }
    Scaffold(
        bottomBar = {
            if (!watching) {
                Column {
                    MiniPlayer(container.playback, open = actions.play)
                    BottomBar(navigation)
                }
            }
        },
    ) { insets ->
        // The player screens handle the insets themselves, for fullscreen.
        val inside = if (watching) Modifier else Modifier.padding(insets).consumeWindowInsets(insets)
        NavHost(navigation, startDestination = FeedRoute, modifier = inside) {
            composable<FeedRoute> {
                FeedScreen(viewModel { FeedViewModel(container.feed, session, container.settings.prefs) }, actions)
            }
            composable<SearchRoute> { SearchScreen(viewModel { SearchViewModel(container.browse, session) }, actions) }
            composable<AccountRoute> {
                MeScreen(
                    viewModel { MeViewModel(container.accounts, container.downloads, session) },
                    openSettings = { navigation.navigate(SettingsRoute) },
                    openCookies = { navigation.navigate(CookiesRoute) },
                    openTwitch = { navigation.navigate(TwitchAccountRoute) },
                )
            }
            composable<CookiesRoute> {
                CookiesScreen(viewModel { CookiesViewModel(container.library, session) }, back = { navigation.popBackStack() })
            }
            composable<LibraryRoute> {
                LibraryScreen(
                    viewModel { LibraryViewModel(container.library, session) },
                    viewModel { DownloadsViewModel(container.downloads, session) },
                    actions,
                )
            }
            composable<PlaylistRoute> { entry ->
                val id = entry.toRoute<PlaylistRoute>().id
                val model = viewModel { PlaylistViewModel(container.library, session, id) }
                val inList = actions.copy(play = { if (it is PlayTarget.YouTube) watchIn(it.id, id) else actions.play(it) })
                PlaylistScreen(model, inList, back = { navigation.popBackStack() })
            }
            composable<SettingsRoute> {
                val model = viewModel { SettingsViewModel(container.settings, session) }
                SettingsScreen(model, back = { navigation.popBackStack() })
            }
            composable<ChannelRoute> { entry ->
                val id = entry.toRoute<ChannelRoute>().id
                val model = viewModel { ChannelViewModel(container.browse, container.news, session, id) }
                ChannelScreen(model, actions, back = { navigation.popBackStack() })
            }
            composable<WatchRoute> { entry ->
                val (id, list) = entry.toRoute<WatchRoute>()
                val model = viewModel {
                    WatchViewModel(
                        container.watch,
                        container.library,
                        container.chats,
                        container.downloads,
                        container.playback,
                        session,
                        id,
                        list,
                    )
                }
                WatchScreen(model, container.playback, actions, watchIn)
            }
            composable<TwitchChannelRoute> { entry ->
                val login = entry.toRoute<TwitchChannelRoute>().login
                val model = viewModel {
                    TwitchChannelViewModel(
                        container.twitch,
                        container.accounts,
                        container.chats,
                        container.news,
                        container.playback,
                        session,
                        login,
                    )
                }
                val linkAccount = { navigation.navigate(TwitchAccountRoute) }
                TwitchChannelScreen(model, container.playback, actions, linkAccount)
            }
            composable<BroadcastRoute> { entry ->
                val id = entry.toRoute<BroadcastRoute>().id
                val model = viewModel { BroadcastViewModel(container.watch, container.chats, container.playback, session, id) }
                BroadcastScreen(model, container.playback, actions)
            }
            composable<TwitchAccountRoute> {
                val model = viewModel { TwitchAccountViewModel(container.twitch, container.accounts, session) }
                TwitchAccountScreen(model, actions, back = { navigation.popBackStack() })
            }
        }
    }
}

@Composable
private fun BottomBar(navigation: NavController) {
    val current by navigation.currentBackStackEntryAsState()
    NavigationBar {
        for (tab in Tab.entries) {
            NavigationBarItem(
                selected = current?.destination?.hierarchy?.any { it.hasRoute(tab.route::class) } == true,
                onClick = {
                    navigation.navigate(tab.route) {
                        popUpTo(navigation.graph.findStartDestination().id) { saveState = true }
                        launchSingleTop = true
                        restoreState = true
                    }
                },
                icon = { Icon(painterResource(tab.icon), contentDescription = null) },
                label = { Text(stringResource(tab.label)) },
            )
        }
    }
}

private fun route(target: PlayTarget): Any = when (target) {
    is PlayTarget.YouTube -> WatchRoute(target.id)
    is PlayTarget.TwitchChannel -> TwitchChannelRoute(target.login)
    is PlayTarget.TwitchBroadcast -> BroadcastRoute(target.id)
}

/** The screens with the player on them. */
private val PLAYER_ROUTES = listOf(WatchRoute::class, TwitchChannelRoute::class, BroadcastRoute::class)

private fun Context.browse(address: String) {
    try {
        startActivity(Intent(Intent.ACTION_VIEW, address.toUri()))
    } catch (_: ActivityNotFoundException) {
        Toast.makeText(this, R.string.no_browser, Toast.LENGTH_SHORT).show()
    }
}
