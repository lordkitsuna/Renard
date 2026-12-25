package app.renard.ui.common

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyGridScope
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.grid.rememberLazyGridState
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import app.renard.R
import app.renard.data.Card
import app.renard.ui.Problem

/** How many cards before the end the next page is asked for. */
private const val AHEAD = 6

/**
 * Cards in as many columns as fit, below an optional [header]; asks for
 * [more] near the end. [empty] is shown when there is nothing at all.
 */
@Composable
fun CardList(
    state: PagerState,
    empty: String,
    actions: CardActions,
    more: () -> Unit,
    retry: () -> Unit,
    modifier: Modifier = Modifier,
    card: @Composable (Card) -> Unit = { CardRow(it, actions) },
    header: LazyGridScope.() -> Unit = {},
) {
    val grid = rememberLazyGridState()
    val nearEnd by remember {
        derivedStateOf {
            val info = grid.layoutInfo
            (info.visibleItemsInfo.lastOrNull()?.index ?: 0) >= info.totalItemsCount - AHEAD
        }
    }
    // Again after each page: a short one may leave the end in sight.
    LaunchedEffect(nearEnd, state.cards.size, state.loading) { if (nearEnd && !state.loading) more() }
    LazyVerticalGrid(
        columns = GridCells.Adaptive(minSize = 300.dp),
        modifier = modifier.fillMaxSize(),
        state = grid,
        contentPadding = PaddingValues(12.dp),
        horizontalArrangement = Arrangement.spacedBy(16.dp),
        verticalArrangement = Arrangement.spacedBy(20.dp),
    ) {
        header()
        items(state.cards, key = { it.key }) { card(it) }
        item(span = { GridItemSpan(maxLineSpan) }) {
            Box(Modifier.fillMaxWidth().padding(16.dp), contentAlignment = Alignment.Center) {
                when {
                    state.error != null -> Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        Problem(state.error, retry = retry)
                        Button(onClick = retry) { Text(stringResource(R.string.retry)) }
                    }
                    state.loading -> CircularProgressIndicator()
                    state.cards.isEmpty() && state.complete ->
                        Text(empty, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }
        }
    }
}
