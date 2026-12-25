package app.renard.ui

import android.annotation.SuppressLint
import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.widget.Toast
import androidx.annotation.DrawableRes
import androidx.annotation.StringRes
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.consumeWindowInsets
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Icon
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.NavigationRail
import androidx.compose.material3.NavigationRailItem
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.core.net.toUri
import androidx.lifecycle.viewmodel.compose.viewModel
import androidx.navigation.NavBackStackEntry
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
import app.renard.data.BrowseRepository
import app.renard.data.LinkTarget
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
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.launch
import kotlinx.serialization.Serializable

@Serializable
private data object FeedRoute

@Serializable
private data class SearchRoute(val query: String? = null)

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
private data class BroadcastRoute(val id: String, val start: Long? = null)

@Serializable
private data class WatchRoute(val id: String, val list: String? = null, val start: Long? = null)

private enum class Tab(val route: Any, @param:StringRes val label: Int, @param:DrawableRes val icon: Int) {
    FEED(FeedRoute, R.string.feed, R.drawable.ic_feed),
    SEARCH(SearchRoute(), R.string.search, R.drawable.ic_search),
    LIBRARY(LibraryRoute, R.string.library, R.drawable.ic_library),
    ACCOUNT(AccountRoute, R.string.account, R.drawable.ic_account),
}

/** Everything behind the sign-in form; it shows what is [asked] for. */
@Composable
fun SignedInApp(container: AppContainer, session: StoredSession, asked: MutableStateFlow<LinkTarget?>) {
    val navigation = rememberNavController()
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val links = remember(navigation, context, session) { LinkOpener(navigation, context, scope, container.browse, session) }
    val actions = remember(navigation, context, session) {
        CardActions(
            play = { target -> navigation.navigate(route(target)) },
            openChannel = { id -> navigation.navigate(ChannelRoute(id)) },
            openWeb = context::browse,
            openPlaylist = { id -> navigation.navigate(PlaylistRoute(id)) },
            openLink = links::open,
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
            // Its address may well lead back to this app.
            if (target is LinkTarget.Web) context.tell(R.string.link_unknown) else links.open(target)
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
    val rail = LocalWindowInfo.current.containerDpSize.width >= RAIL_FROM
    Scaffold(
        bottomBar = {
            if (!watching) {
                Column {
                    MiniPlayer(container.playback, open = actions.play)
                    if (!rail) BottomBar(navigation)
                }
            }
        },
    ) { insets ->
        // The player screens handle the insets themselves, for fullscreen.
        val inside = if (watching) Modifier else Modifier.padding(insets).consumeWindowInsets(insets)
        Row(inside) {
            if (rail && !watching) SideBar(navigation)
            NavHost(navigation, startDestination = FeedRoute, modifier = Modifier.weight(1f)) {
                composable<FeedRoute> {
                    FeedScreen(viewModel { FeedViewModel(container.feed, session, container.settings.prefs) }, actions)
                }
                composable<SearchRoute> { entry ->
                    val query = entry.toRoute<SearchRoute>().query
                    SearchScreen(viewModel { SearchViewModel(container.browse, session, query) }, actions)
                }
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
                    val (id, list, start) = entry.toRoute<WatchRoute>()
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
                            start,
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
                    val (id, start) = entry.toRoute<BroadcastRoute>()
                    val model = viewModel {
                        BroadcastViewModel(container.watch, container.chats, container.playback, session, id, start)
                    }
                    BroadcastScreen(model, container.playback, actions)
                }
                composable<TwitchAccountRoute> {
                    val model = viewModel { TwitchAccountViewModel(container.twitch, container.accounts, session) }
                    TwitchAccountScreen(model, actions, back = { navigation.popBackStack() })
                }
            }
        }
    }
}

/** Wide enough for the tabs at the side, which leaves lists more height. */
private val RAIL_FROM = 600.dp

@Composable
private fun BottomBar(navigation: NavController) {
    val current by navigation.currentBackStackEntryAsState()
    NavigationBar {
        for (tab in Tab.entries) {
            NavigationBarItem(
                selected = tab.isShown(current),
                onClick = { navigation.openTab(tab) },
                icon = { Icon(painterResource(tab.icon), contentDescription = null) },
                label = { Text(stringResource(tab.label)) },
            )
        }
    }
}

@Composable
private fun SideBar(navigation: NavController) {
    val current by navigation.currentBackStackEntryAsState()
    NavigationRail {
        for (tab in Tab.entries) {
            NavigationRailItem(
                selected = tab.isShown(current),
                onClick = { navigation.openTab(tab) },
                icon = { Icon(painterResource(tab.icon), contentDescription = null) },
                label = { Text(stringResource(tab.label)) },
            )
        }
    }
}

private fun Tab.isShown(entry: NavBackStackEntry?): Boolean =
    entry?.destination?.hierarchy?.any { it.hasRoute(route::class) } == true

private fun NavController.openTab(tab: Tab) = navigate(tab.route) {
    popUpTo(graph.findStartDestination().id) { saveState = true }
    launchSingleTop = true
    restoreState = true
}

private fun route(target: PlayTarget, start: Long? = null, list: String? = null): Any = when (target) {
    is PlayTarget.YouTube -> WatchRoute(target.id, list, start)
    is PlayTarget.TwitchChannel -> TwitchChannelRoute(target.login)
    is PlayTarget.TwitchBroadcast -> BroadcastRoute(target.id, start)
}

private const val NOT_FOUND = 404

/** Shows where links lead, after asking the server if they do not say. */
private class LinkOpener(
    private val navigation: NavController,
    private val context: Context,
    private val scope: CoroutineScope,
    private val browse: BrowseRepository,
    private val session: StoredSession,
) {
    fun open(link: LinkTarget) {
        when (link) {
            // Only the player's screen can go there.
            is LinkTarget.Moment -> Unit
            is LinkTarget.Play -> navigation.navigate(route(link.target, link.start, link.list))
            is LinkTarget.Channel -> navigation.navigate(ChannelRoute(link.id))
            is LinkTarget.Playlist -> navigation.navigate(PlaylistRoute(link.id))
            is LinkTarget.Search -> navigation.navigate(SearchRoute(link.query))
            is LinkTarget.Web -> context.browse(link.url)
            is LinkTarget.NamedChannel -> look { browse.channelId(session, link)?.let(::ChannelRoute) }
            is LinkTarget.Clip -> look { WatchRoute(browse.clippedVideo(session, link.id)) }
        }
    }

    private fun look(find: suspend () -> Any?) {
        scope.launch {
            try {
                find()?.let(navigation::navigate) ?: context.tell(R.string.link_unknown)
            } catch (error: ApiException) {
                val missing = error is ApiException.Refused && error.status == NOT_FOUND
                val text = if (missing) ErrorText(R.string.link_dead) else error.toErrorText()
                Toast.makeText(context, context.getString(text.id, text.detail), Toast.LENGTH_LONG).show()
            }
        }
    }
}

/** The screens with the player on them. */
private val PLAYER_ROUTES = listOf(WatchRoute::class, TwitchChannelRoute::class, BroadcastRoute::class)

// It only matters whether this app would open it, and that one it can see.
@SuppressLint("QueryPermissionsNeeded")
private fun Context.browse(address: String) {
    val view = Intent(Intent.ACTION_VIEW, address.toUri())
    // What this app cannot show must not come back to it: any browser then.
    if (view.resolveActivity(packageManager)?.packageName == packageName) {
        view.selector = Intent(Intent.ACTION_VIEW, Uri.fromParts("https", "", null)).addCategory(Intent.CATEGORY_BROWSABLE)
    }
    try {
        startActivity(view)
    } catch (_: ActivityNotFoundException) {
        tell(R.string.no_browser)
    }
}

private fun Context.tell(@StringRes text: Int) = Toast.makeText(this, text, Toast.LENGTH_SHORT).show()
