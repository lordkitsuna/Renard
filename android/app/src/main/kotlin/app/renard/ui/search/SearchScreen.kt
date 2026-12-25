package app.renard.ui.search

import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.renard.R
import app.renard.ui.common.CardActions
import app.renard.ui.common.CardList

/** Search with suggestions while typing. */
@Composable
fun SearchScreen(model: SearchViewModel, actions: CardActions, modifier: Modifier = Modifier) {
    val state by model.state.collectAsStateWithLifecycle()
    val results by model.results.state.collectAsStateWithLifecycle()
    val focus = LocalFocusManager.current
    Column(modifier) {
        OutlinedTextField(
            value = state.query,
            onValueChange = model::type,
            modifier = Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 8.dp),
            placeholder = { Text(stringResource(R.string.search_hint)) },
            leadingIcon = { Icon(painterResource(R.drawable.ic_search), contentDescription = null) },
            singleLine = true,
            keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
            keyboardActions = KeyboardActions(onSearch = {
                focus.clearFocus()
                model.search()
            }),
        )
        if (!state.submitted) {
            LazyColumn {
                items(state.suggestions) { suggestion ->
                    Text(
                        suggestion,
                        Modifier
                            .fillMaxWidth()
                            .clickable {
                                focus.clearFocus()
                                model.search(suggestion)
                            }
                            .padding(horizontal = 24.dp, vertical = 14.dp),
                    )
                }
            }
            return@Column
        }
        Row(
            Modifier.horizontalScroll(rememberScrollState()).padding(horizontal = 12.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            for (filter in SearchFilter.entries) {
                FilterChip(
                    selected = state.filter == filter,
                    onClick = { model.search(filter = filter) },
                    label = { Text(stringResource(filter.label)) },
                )
            }
        }
        CardList(
            state = results,
            empty = stringResource(R.string.search_empty),
            actions = actions,
            more = model.results::more,
            retry = model.results::retry,
        )
    }
}
