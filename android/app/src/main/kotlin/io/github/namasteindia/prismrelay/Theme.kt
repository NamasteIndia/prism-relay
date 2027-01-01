package io.github.namasteindia.prismrelay

import androidx.activity.compose.LocalActivity
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.LocalTextStyle
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.SideEffect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.text.ExperimentalTextApi
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontVariation
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.sp
import androidx.core.view.WindowCompat

/** The accents to choose from; the first is the one of app/src/design/tokens.css. */
val Accents = listOf(Color(0xFF6461F2), Color(0xFF36C5E6), Color(0xFF2FC489), Color(0xFFF2B54A), Color(0xFFD03A64))

private val DarkBase = Color(0xFF0D0E13)

private fun dark(accent: Color, standard: Boolean) = darkColorScheme(
    primary = if (standard) Color(0xFF8E8CFF) else lerp(accent, Color.White, .2f), onPrimary = DarkBase,
    primaryContainer = accent, onPrimaryContainer = on(accent),
    secondaryContainer = if (standard) Color(0xFF25244A) else lerp(DarkBase, accent, .24f),
    onSecondaryContainer = if (standard) Color(0xFF8E8CFF) else lerp(accent, Color.White, .2f),
    background = DarkBase, onBackground = Color(0xFFECEEF4),
    surface = DarkBase, onSurface = Color(0xFFECEEF4), onSurfaceVariant = Color(0xFFA3A7B5),
    surfaceContainer = Color(0xFF171821), surfaceContainerLow = Color(0xFF171821),
    surfaceContainerHigh = Color(0xFF20222D), surfaceContainerHighest = Color(0xFF20222D),
    outline = Color(0xFF888DA1), outlineVariant = Color(0xFF2B2D3A),
    tertiary = Color(0xFF3DD68C), error = Color(0xFFFF6B6B),
)

private fun light(accent: Color, standard: Boolean) = lightColorScheme(
    primary = if (standard) Color(0xFF4F4BE0) else lerp(accent, Color.Black, .42f), onPrimary = Color.White,
    primaryContainer = if (standard) Color(0xFF5653EA) else accent, onPrimaryContainer = on(accent),
    secondaryContainer = if (standard) Color(0xFFE3E2FC) else lerp(Color.White, accent, .2f),
    onSecondaryContainer = if (standard) Color(0xFF4F4BE0) else lerp(accent, Color.Black, .42f),
    background = Color(0xFFF3F4F8), onBackground = Color(0xFF111318),
    surface = Color(0xFFF3F4F8), onSurface = Color(0xFF111318), onSurfaceVariant = Color(0xFF4A4F5C),
    surfaceContainer = Color.White, surfaceContainerLow = Color.White,
    surfaceContainerHigh = Color(0xFFE9EBF2), surfaceContainerHighest = Color(0xFFE9EBF2),
    outline = Color(0xFF5E6373), outlineVariant = Color(0xFFDADCE6),
    tertiary = Color(0xFF0A7D50), error = Color(0xFFC42F35),
)

private fun on(c: Color) = if (c.luminance() > .3f) DarkBase else Color.White

@OptIn(ExperimentalTextApi::class)
private val Inter = FontFamily(
    listOf(FontWeight.Normal, FontWeight.Medium, FontWeight.SemiBold, FontWeight.Bold).map {
        Font(R.font.inter, it, variationSettings = FontVariation.Settings(FontVariation.weight(it.weight)))
    },
)

private val Letters = Typography().run {
    fun TextStyle.inter() = copy(fontFamily = Inter, letterSpacing = (-.01).sp)
    Typography(
        displayLarge.inter(), displayMedium.inter(), displaySmall.inter(),
        headlineLarge.inter(), headlineMedium.inter(), headlineSmall.inter(),
        titleLarge.inter(), titleMedium.inter(), titleSmall.inter(),
        bodyLarge.inter().copy(fontSize = 14.5.sp, lineHeight = 20.sp), bodyMedium.inter(), bodySmall.inter(),
        labelLarge.inter(), labelMedium.inter(), labelSmall.inter(),
    )
}

@Composable
fun isDark() = when (Prefs.theme) {
    "dark" -> true
    "light" -> false
    else -> isSystemInDarkTheme()
}

@Composable
fun PrismTheme(content: @Composable () -> Unit) {
    val dark = isDark()
    val n = Prefs.accent.coerceIn(Accents.indices)
    val window = LocalActivity.current?.window
    SideEffect {
        window?.let {
            WindowCompat.getInsetsController(it, it.decorView).apply {
                isAppearanceLightStatusBars = !dark
                isAppearanceLightNavigationBars = !dark
            }
        }
    }
    MaterialTheme(if (dark) dark(Accents[n], n == 0) else light(Accents[n], n == 0), typography = Letters) {
        CompositionLocalProvider(LocalTextStyle provides Letters.bodyLarge, content = content)
    }
}
