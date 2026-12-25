package app.renard.ui.theme

import android.graphics.Color as AndroidColor
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.LocalActivity
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Shapes
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp

// "Ember", the theme of crates/web/assets/app.css: fox orange and amber on
// warm browns. Text on orange is always dark, never white.
private val Accent = Color(0xFFF2762E)
private val Amber = Color(0xFFF6A33B)
private val OnAccent = Color(0xFF1C0F06)

private val Dark = darkColorScheme(
    primary = Accent,
    onPrimary = OnAccent,
    primaryContainer = Color(0xFF55301A),
    onPrimaryContainer = Color(0xFFFFC08F),
    secondary = Amber,
    onSecondary = OnAccent,
    secondaryContainer = Color(0xFF55301A),
    onSecondaryContainer = Color(0xFFFFC08F),
    tertiary = Amber,
    onTertiary = OnAccent,
    background = Color(0xFF120E0B),
    onBackground = Color(0xFFF6EEE5),
    surface = Color(0xFF120E0B),
    onSurface = Color(0xFFF6EEE5),
    onSurfaceVariant = Color(0xFFB8A796),
    surfaceVariant = Color(0xFF271E18),
    surfaceContainerLowest = Color(0xFF120E0B),
    surfaceContainerLow = Color(0xFF17120E),
    surfaceContainer = Color(0xFF1C1612),
    surfaceContainerHigh = Color(0xFF271E18),
    surfaceContainerHighest = Color(0xFF271E18),
    outline = Color(0xFF8A7565),
    outlineVariant = Color(0xFF3A2D24),
    error = Color(0xFFFF7A7A),
    onError = OnAccent,
)

private val Light = lightColorScheme(
    primary = Accent,
    onPrimary = OnAccent,
    primaryContainer = Color(0xFFFBDCC6),
    onPrimaryContainer = Color(0xFF8A3A0A),
    secondary = Color(0xFFA94A0E),
    onSecondary = Color.White,
    secondaryContainer = Color(0xFFFBDCC6),
    onSecondaryContainer = Color(0xFF8A3A0A),
    tertiary = Color(0xFFA94A0E),
    onTertiary = Color.White,
    background = Color(0xFFFAF6F1),
    onBackground = Color(0xFF2B2118),
    surface = Color(0xFFFAF6F1),
    onSurface = Color(0xFF2B2118),
    onSurfaceVariant = Color(0xFF6E5B4B),
    surfaceVariant = Color(0xFFF1E7DC),
    surfaceContainerLowest = Color.White,
    surfaceContainerLow = Color.White,
    surfaceContainer = Color.White,
    surfaceContainerHigh = Color(0xFFF1E7DC),
    surfaceContainerHighest = Color(0xFFF1E7DC),
    outline = Color(0xFF8A7565),
    outlineVariant = Color(0xFFE2D4C5),
    error = Color(0xFFB3261E),
    onError = Color.White,
)

private val Rounded = Shapes(
    small = RoundedCornerShape(8.dp),
    medium = RoundedCornerShape(10.dp),
    large = RoundedCornerShape(10.dp),
)

/** Renard's look; [theme] is `dark`, `light` or, as anything else, the system's. */
@Composable
fun RenardTheme(theme: String, content: @Composable () -> Unit) {
    val dark = when (theme) {
        "dark" -> true
        "light" -> false
        else -> isSystemInDarkTheme()
    }
    SystemBars(dark)
    MaterialTheme(
        colorScheme = if (dark) Dark else Light,
        shapes = Rounded,
        content = content,
    )
}

/** The system's own icons must be readable on the app's theme. */
@Composable
private fun SystemBars(dark: Boolean) {
    val activity = LocalActivity.current as? ComponentActivity ?: return
    LaunchedEffect(activity, dark) {
        activity.enableEdgeToEdge(
            statusBarStyle = SystemBarStyle.auto(AndroidColor.TRANSPARENT, AndroidColor.TRANSPARENT) { dark },
            navigationBarStyle = SystemBarStyle.auto(LIGHT_SCRIM, DARK_SCRIM) { dark },
        )
    }
}

// Behind the navigation buttons: the theme's backgrounds, see-through.
private const val LIGHT_SCRIM = 0xE6FAF6F1.toInt()
private const val DARK_SCRIM = 0xE6120E0B.toInt()
