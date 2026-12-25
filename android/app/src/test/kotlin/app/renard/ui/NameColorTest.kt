package app.renard.ui

import androidx.compose.ui.graphics.Color
import app.renard.ui.chat.nameColor
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Test

class NameColorTest {
    @Test
    fun unreadableColoursAreChanged() {
        assertEquals("readable as it is", Color.Red, nameColor("#ff0000", Color.Black))
        assertNotEquals(Color.Blue, nameColor("#0000ff", Color.Black))
        assertNotEquals(Color.Yellow, nameColor("#FFFF00", Color.White))
        for (none in listOf(null, "", "red", "#12345", "#1234567", "#zzzzzz")) assertNull("$none", nameColor(none, Color.Black))
    }
}
