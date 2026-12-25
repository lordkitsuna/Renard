package app.renard.chat

import app.renard.data.api.ChatAssets
import app.renard.data.api.ChatMessage

/** Where a chat's emotes come from. */
data class ChatPictures(
    /** The server's image proxy, for Twitch's own emotes. */
    val proxy: String? = null,
    val emotes: Map<String, ChatAssets.Emote> = emptyMap(),
) {
    fun of(emote: ChatMessage.Emote): String? = when {
        emote.url != null -> emote.url
        // The one address the proxy serves without the server's signature.
        proxy != null && EMOTE_ID.matches(emote.id) ->
            "$proxy/emoticons/v2/${emote.id}/default/dark/1.0?host=static-cdn.jtvnw.net"
        else -> null
    }

    private companion object {
        val EMOTE_ID = Regex("[A-Za-z0-9_-]+")
    }
}

/** A part of a message. */
sealed interface Piece {
    val text: String

    data class Plain(override val text: String) : Piece

    /** [text] shown as [pictures], drawn one over the other. */
    data class Emote(override val text: String, val pictures: List<String>) : Piece
}

/** The message's text with its emotes as pictures. */
fun ChatMessage.pieces(pictures: ChatPictures): List<Piece> {
    val pieces = mutableListOf<Piece>()
    val length = text.codePointCount(0, text.length)
    var done = 0
    for (emote in emotes.sortedBy { it.start }) {
        if (emote.start < done || emote.end < emote.start || emote.end >= length) continue
        words(part(done, emote.start), pictures, pieces)
        val word = part(emote.start, emote.end + 1)
        val picture = pictures.of(emote)
        pieces += if (picture == null) Piece.Plain(word) else Piece.Emote(word, listOf(picture))
        done = emote.end + 1
    }
    words(part(done, length), pictures, pieces)
    return pieces
}

/** The code points from [start] up to [end]. */
private fun ChatMessage.part(start: Int, end: Int): String =
    text.substring(text.offsetByCodePoints(0, start), text.offsetByCodePoints(0, end))

/** Adds [text] to [pieces]; whole words may be the channel's emotes. */
private fun words(text: String, pictures: ChatPictures, pieces: MutableList<Piece>) {
    val plain = StringBuilder()
    for (word in WORD_ENDS.split(text)) {
        val emote = pictures.emotes[word]
        if (emote == null) {
            plain.append(word)
            continue
        }
        val below = pieces.lastOrNull() as? Piece.Emote
        if (emote.zeroWidth && below != null && plain.isBlank()) {
            pieces[pieces.lastIndex] = Piece.Emote("${below.text} $word", below.pictures + emote.url)
        } else {
            if (plain.isNotEmpty()) pieces += Piece.Plain(plain.toString())
            pieces += Piece.Emote(word, listOf(emote.url))
        }
        plain.clear()
    }
    if (plain.isNotEmpty()) pieces += Piece.Plain(plain.toString())
}

/** Between a word and the space next to it, so that nothing is lost. */
private val WORD_ENDS = Regex("""(?<=\s)(?=\S)|(?<=\S)(?=\s)""")
