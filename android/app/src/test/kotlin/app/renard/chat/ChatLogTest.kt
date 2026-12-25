package app.renard.chat

import app.renard.data.api.ChatAssets
import app.renard.data.api.ChatEvent
import app.renard.data.api.ChatMessage
import app.renard.data.api.RoomState
import app.renard.data.api.chatEvent
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class ChatLogTest {
    private fun ChatLog.texts() = lines.filterIsInstance<ChatLine.Message>().map { it.message.text }

    @Test
    fun theServersEventsAreRead() {
        val message = """{"message":{"id":"m1","tsMs":1,"login":"a","displayName":"A","color":null,"badges":[],
            "text":"hi","emotes":[{"id":"25","start":0,"end":1}],"replyTo":null,"isAction":false}}"""
        val said = chatEvent(message) as ChatEvent.Said
        assertEquals("hi", said.message.text)
        assertEquals(listOf(ChatMessage.Emote("25", 0, 1)), said.message.emotes)
        val cases = mapOf(
            "\"connected\"" to ChatEvent.Connected,
            """{"disconnected":{"reason":"x"}}""" to ChatEvent.Disconnected,
            """{"notice":{"kind":"raid","text":"Raid!","user":null}}""" to ChatEvent.Notice("Raid!"),
            """{"clearChat":{"login":"a","messageId":null,"durationSecs":5}}""" to ChatEvent.Cleared("a"),
            """{"clearMsg":{"login":"a","messageId":"m1"}}""" to ChatEvent.Removed("m1"),
            """{"roomState":{"slowSeconds":5}}""" to ChatEvent.Room(RoomState(slowSeconds = 5)),
            """{"poll":{}}""" to null,
            "{}" to null,
            "[]" to null,
            "not json" to null,
            """{"message":{}}""" to null,
        )
        for ((data, event) in cases) assertEquals(data, event, chatEvent(data))
    }

    @Test
    fun moderatorsTakeMessagesBack() {
        val said = listOf(ChatMessage(id = "1", login = "a", text = "x"), ChatMessage(id = "2", login = "b", text = "y"))
        val log = said.fold(ChatLog(), ChatLog::plus)
        assertEquals(listOf("y"), (log + ChatEvent.Removed("1")).texts())
        assertEquals("no id removes nothing", 2, (log + ChatEvent.Removed("") + ChatEvent.Removed(null)).lines.size)
        val banned = (log + ChatEvent.Cleared("B")).lines.map { (it as ChatLine.Message).removed }
        assertEquals(listOf(false, true), banned)
        assertEquals(ChatLine.Emptied(2), (log + ChatEvent.Cleared()).lines.last())
    }

    @Test
    fun anAnswerNamesWhoItAnswers() {
        val log = ChatLog() + ChatMessage(id = "1", displayName = "Ann", text = "x") +
            ChatMessage(id = "2", text = "y", replyTo = "1") + ChatMessage(id = "3", text = "z", replyTo = "gone")
        assertEquals(listOf(null, "Ann", null), log.lines.map { (it as ChatLine.Message).answers })
    }

    @Test
    fun onlyTheNewestLinesStay() {
        val log = (1..250).fold(ChatLog()) { log, number -> log + ChatMessage(text = "$number") }
        assertEquals(200, log.lines.size)
        assertEquals("250", log.texts().last())
        assertEquals("keys stay unique", 200, log.lines.distinctBy { it.key }.size)
    }

    @Test
    fun theRoomKeepsWhatDidNotChange() {
        val log = ChatLog() + ChatEvent.Room(RoomState(slowSeconds = 5, subsOnly = true)) +
            ChatEvent.Room(RoomState(slowSeconds = 0))
        assertEquals(RoomState(slowSeconds = 0, subsOnly = true), log.room)
    }

    @Test
    fun emotesBecomePictures() {
        val pictures = ChatPictures(
            proxy = "https://r.example/proxy",
            emotes = mapOf("Pog" to ChatAssets.Emote("p", false), "Rain" to ChatAssets.Emote("r", true)),
        )
        fun pieces(text: String, vararg emotes: ChatMessage.Emote) = ChatMessage(text = text, emotes = emotes.toList()).pieces(pictures)
        val kappa = "https://r.example/proxy/emoticons/v2/25/default/dark/1.0?host=static-cdn.jtvnw.net"

        assertEquals("the ranges count code points", listOf(
            Piece.Plain("🦊 "),
            Piece.Emote("Kappa", listOf(kappa)),
            Piece.Plain(" !"),
        ), pieces("🦊 Kappa !", ChatMessage.Emote("25", 2, 6)))
        assertEquals(listOf(
            Piece.Plain("a "),
            Piece.Emote("Pog Rain", listOf("p", "r")),
            Piece.Plain(" Pogs  b"),
        ), pieces("a Pog Rain Pogs  b"))
        assertEquals("alone it covers nothing", listOf(Piece.Emote("Rain", listOf("r"))), pieces("Rain"))
        assertEquals(listOf(Piece.Emote(":fox:", listOf("u"))), pieces(":fox:", ChatMessage.Emote("x/y", 0, 4, url = "u")))
        val bad = arrayOf(ChatMessage.Emote("25", 5, 9), ChatMessage.Emote("25", -1, 0), ChatMessage.Emote("../x", 0, 1))
        assertEquals("abc", pieces("abc", *bad).joinToString("") { it.text })
        assertNull(ChatPictures().of(ChatMessage.Emote("25", 0, 1)))
    }
}
