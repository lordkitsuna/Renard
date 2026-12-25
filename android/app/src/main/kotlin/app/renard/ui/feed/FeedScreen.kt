package app.renard.ui.feed

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Text
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.renard.R
import app.renard.ui.Problem
import app.renard.ui.common.CardActions
import app.renard.ui.common.CardList
import app.renard.ui.common.SideCard
import app.renard.ui.common.VideoCard

/** The subscription feed: live channels first, then newest uploads. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun FeedScreen(model: FeedViewModel, actions: CardActions, modifier: Modifier = Modifier) {
    val state by model.state.collectAsStateWithLifecycle()
    PullToRefreshBox(isRefreshing = state.refreshing, onRefresh = model::refresh, modifier = modifier) {
        CardList(
            state = state.list,
            empty = stringResource(R.string.feed_empty),
            actions = actions,
            more = model::more,
            retry = model::retryMore,
        ) {
            item(key = "filters", span = { GridItemSpan(maxLineSpan) }) { Filters(state, model) }
            state.problem?.let { problem ->
                item(key = "problem", span = { GridItemSpan(maxLineSpan) }) {
                    Problem(problem, retry = model::refresh)
                }
            }
            if (state.live.isNotEmpty()) {
                item(key = "live", span = { GridItemSpan(maxLineSpan) }) {
                    LazyRow(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                        items(state.live, key = { it.key }) { VideoCard(it, actions, SideCard) }
                    }
                }
            }
        }
    }
}

@Composable
private fun Filters(state: FeedState, model: FeedViewModel) {
    val filter = state.filter
    Row(
        modifier = Modifier.horizontalScroll(rememberScrollState()),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        FilterChip(
            selected = filter.hideWatched,
            onClick = { model.show(filter.copy(hideWatched = !filter.hideWatched)) },
            label = { Text(stringResource(R.string.hide_watched)) },
        )
        if (state.groups.isNotEmpty()) {
            FilterChip(
                selected = filter.group == null,
                onClick = { model.show(filter.copy(group = null)) },
                label = { Text(stringResource(R.string.all_channels)) },
            )
        }
        for (group in state.groups) {
            FilterChip(
                selected = filter.group == group.id,
                onClick = { model.show(filter.copy(group = group.id)) },
                label = { Text(group.title) },
            )
        }
    }
}
