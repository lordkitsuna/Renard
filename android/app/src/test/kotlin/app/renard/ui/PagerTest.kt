package app.renard.ui

import app.renard.R
import app.renard.data.Card
import app.renard.data.ChannelLink
import app.renard.data.Page
import app.renard.data.api.ApiException
import app.renard.ui.common.Pager
import java.io.IOException
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class PagerTest {
    private fun card(key: String) = Card.Channel(key, ChannelLink(key, key, null), null)

    private fun Pager.keys() = state.value.cards.map { it.key }

    @Test
    fun loadsUntilTheLastPageWithoutRepeats() = runTest {
        val pager = Pager(this)
        val asked = mutableListOf<String?>()
        pager.open { next ->
            asked += next
            if (next == null) Page(listOf(card("a"), card("b")), "2") else Page(listOf(card("b"), card("c")), null)
        }
        advanceUntilIdle()
        repeat(3) {
            pager.more()
            advanceUntilIdle()
        }
        assertEquals(listOf("a", "b", "c"), pager.keys())
        assertEquals("nothing is asked after the last page", listOf(null, "2"), asked)
        assertTrue(pager.state.value.complete)
    }

    @Test
    fun anErrorKeepsTheCardsAndWaitsForARetry() = runTest {
        val pager = Pager(this)
        var broken = true
        pager.open { next ->
            when {
                next == null -> Page(listOf(card("a")), "2")
                broken -> throw ApiException.Unreachable(IOException())
                else -> Page(listOf(card("b")), null)
            }
        }
        advanceUntilIdle()
        pager.more()
        advanceUntilIdle()
        assertEquals(R.string.error_network, pager.state.value.error?.id)
        broken = false
        pager.more()
        advanceUntilIdle()
        assertEquals("scrolling does not hammer a broken server", listOf("a"), pager.keys())
        pager.retry()
        advanceUntilIdle()
        assertEquals(listOf("a", "b"), pager.keys())
    }

    @Test
    fun openingAnotherListDropsTheOldAnswer() = runTest {
        val pager = Pager(this)
        pager.open { awaitCancellation() }
        pager.open { Page(listOf(card("new")), null) }
        advanceUntilIdle()
        assertEquals(listOf("new"), pager.keys())
        assertFalse(pager.state.value.loading)
    }

    @Test
    fun aRefreshPutsNewCardsOnTopAndKeepsTheRest() = runTest {
        val pager = Pager(this)
        var newest = listOf(card("b"))
        pager.open { next -> if (next == null) Page(newest, "2") else Page(listOf(card("c")), null) }
        advanceUntilIdle()
        pager.more()
        advanceUntilIdle()
        newest = listOf(card("a"), card("b"))
        pager.refresh()
        advanceUntilIdle()
        assertEquals(listOf("a", "b", "c"), pager.keys())
        assertTrue("the end is still known", pager.state.value.complete)
        pager.remove("b")
        assertEquals(listOf("a", "c"), pager.keys())
    }
}
