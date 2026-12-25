package app.renard.ui.common

import android.icu.text.CompactDecimalFormat
import android.text.format.DateUtils
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.platform.LocalConfiguration
import androidx.core.text.HtmlCompat

/** A count in short form, such as "1.2M". */
@Composable
fun compact(count: Long): String {
    val locale = LocalConfiguration.current.locales[0]
    val format = remember(locale) {
        CompactDecimalFormat.getInstance(locale, CompactDecimalFormat.CompactStyle.SHORT)
    }
    return format.format(count)
}

/** A moment relative to now, such as "3 days ago" or "in 2 hours". */
fun relativeTime(millis: Long): String = DateUtils.getRelativeTimeSpanString(
    millis,
    System.currentTimeMillis(),
    DateUtils.MINUTE_IN_MILLIS,
).toString()

/** The text of the server's HTML. */
fun plainText(html: String): String = HtmlCompat.fromHtml(html, HtmlCompat.FROM_HTML_MODE_COMPACT).toString().trim()
