package com.veridex.app.ui.theme

import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color

val VeridexNavy = Color(0xFF182C4E)
val VeridexNavyLight = Color(0xFF284676)
val VeridexGold = Color(0xFFB68D40)
val VeridexGoldBright = Color(0xFFD9B263)
val VeridexSuccess = Color(0xFF15803D)
val VeridexDanger = Color(0xFFDC2626)
val VeridexImportantBgLight = Color(0xFFFFF8E6)
val VeridexImportantBgDark = Color(0xFF332914)

private val LightColors = lightColorScheme(
    primary = VeridexNavy,
    onPrimary = Color.White,
    primaryContainer = Color(0xFFE6ECF5),
    onPrimaryContainer = VeridexNavy,
    secondary = VeridexGold,
    onSecondary = Color.White,
    secondaryContainer = VeridexImportantBgLight,
    onSecondaryContainer = Color(0xFF5E430F),
    background = Color(0xFFF4F6FA),
    onBackground = Color(0xFF0F172A),
    surface = Color.White,
    onSurface = Color(0xFF0F172A),
    surfaceVariant = Color(0xFFEEF2F7),
    onSurfaceVariant = Color(0xFF475569),
    outline = Color(0xFFCBD5E1),
    error = VeridexDanger,
)

private val DarkColors = darkColorScheme(
    primary = Color(0xFF7FA6DC),
    onPrimary = Color(0xFF0C182B),
    primaryContainer = Color(0xFF1E3254),
    onPrimaryContainer = Color(0xFFE2EBF8),
    secondary = VeridexGoldBright,
    onSecondary = Color(0xFF241B08),
    secondaryContainer = VeridexImportantBgDark,
    onSecondaryContainer = Color(0xFFFDE68A),
    background = Color(0xFF0D131F),
    onBackground = Color(0xFFF1F5F9),
    surface = Color(0xFF141C2C),
    onSurface = Color(0xFFF1F5F9),
    surfaceVariant = Color(0xFF1E293B),
    onSurfaceVariant = Color(0xFF94A3B8),
    outline = Color(0xFF334155),
    error = Color(0xFFF87171),
)

@Composable
fun VeridexTheme(
    darkTheme: Boolean,
    content: @Composable () -> Unit,
) {
    MaterialTheme(
        colorScheme = if (darkTheme) DarkColors else LightColors,
        content = content,
    )
}

fun parseHexColor(hex: String, fallback: Color = VeridexNavy): Color {
    val clean = hex.trim().removePrefix("#")
    if (clean.length != 6) return fallback
    return runCatching {
        Color(android.graphics.Color.parseColor("#$clean"))
    }.getOrDefault(fallback)
}
