package app.renard.ui.chat

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.graphics.luminance

/**
 * The colour a user chose, as `#rrggbb`, made readable on [background];
 * null if they chose none.
 */
fun nameColor(chosen: String?, background: Color): Color? {
    val rgb = chosen?.takeIf(HEX::matches)?.drop(1)?.toLong(radix = 16) ?: return null
    val color = Color(0xFF000000 or rgb)
    val towards = if (background.luminance() < 0.5f) Color.White else Color.Black
    return STEPS.map { lerp(color, towards, it / 10f) }.first { contrast(it, background) >= READABLE }
}

/** WCAG's contrast ratio. */
private fun contrast(one: Color, other: Color): Float {
    val (low, high) = listOf(one.luminance(), other.luminance()).sorted()
    return (high + 0.05f) / (low + 0.05f)
}

private val HEX = Regex("#[0-9a-fA-F]{6}")

/** Tenths of the way to white or black, where the contrast is highest. */
private val STEPS = 0..10

/** WCAG's minimum for text. */
private const val READABLE = 4.5f
