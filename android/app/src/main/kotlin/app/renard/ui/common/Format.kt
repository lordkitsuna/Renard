package app.renard.ui.common

import android.icu.text.CompactDecimalFormat
import android.text.format.DateUtils
import androidx.annotation.PluralsRes
import androidx.annotation.StringRes
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.res.pluralStringResource
import app.renard.R

/** A count in short form, such as "1.2M". */
@Composable
fun compact(count: Long): String {
    val locale = LocalConfiguration.current.locales[0]
    val format = remember(locale) {
        CompactDecimalFormat.getInstance(locale, CompactDecimalFormat.CompactStyle.SHORT)
    }
    return format.format(count)
}

/** Such as "1.2M views". */
@Composable
fun counted(@PluralsRes unit: Int, count: Long): String =
    // Languages choose the form by small numbers or the last digits.
    pluralStringResource(unit, if (count > Int.MAX_VALUE) Int.MAX_VALUE else count.toInt(), compact(count))

/** A moment relative to now, such as "3 days ago" or "in 2 hours". */
fun relativeTime(millis: Long): String = DateUtils.getRelativeTimeSpanString(
    millis,
    System.currentTimeMillis(),
    DateUtils.MINUTE_IN_MILLIS,
).toString()

/** The name of a SponsorBlock category. */
@StringRes
fun segmentName(category: String): Int = when (category) {
    "selfpromo" -> R.string.skip_selfpromo
    "interaction" -> R.string.skip_interaction
    "intro" -> R.string.skip_intro
    "outro" -> R.string.skip_outro
    "preview" -> R.string.skip_preview
    "music_offtopic" -> R.string.skip_music
    "filler" -> R.string.skip_filler
    else -> R.string.skip_sponsor
}
