package io.github.namasteindia.prismrelay

import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color

// The colours of app/src/design/tokens.css.
private val Dark = darkColorScheme(
    primary = Color(0xFF8E8CFF), onPrimary = Color(0xFF0D0E13),
    primaryContainer = Color(0xFF6461F2), onPrimaryContainer = Color.White,
    secondaryContainer = Color(0xFF25244A), onSecondaryContainer = Color(0xFF8E8CFF),
    background = Color(0xFF0D0E13), onBackground = Color(0xFFECEEF4),
    surface = Color(0xFF0D0E13), onSurface = Color(0xFFECEEF4), onSurfaceVariant = Color(0xFFA3A7B5),
    surfaceContainer = Color(0xFF171821), surfaceContainerLow = Color(0xFF171821),
    surfaceContainerHigh = Color(0xFF20222D), surfaceContainerHighest = Color(0xFF20222D),
    outline = Color(0xFF888DA1), outlineVariant = Color(0xFF2B2D3A),
    tertiary = Color(0xFF3DD68C), error = Color(0xFFFF6B6B),
)
private val Light = lightColorScheme(
    primary = Color(0xFF4F4BE0), onPrimary = Color.White,
    primaryContainer = Color(0xFF5653EA), onPrimaryContainer = Color.White,
    secondaryContainer = Color(0xFFE3E2FC), onSecondaryContainer = Color(0xFF4F4BE0),
    background = Color(0xFFF3F4F8), onBackground = Color(0xFF111318),
    surface = Color(0xFFF3F4F8), onSurface = Color(0xFF111318), onSurfaceVariant = Color(0xFF4A4F5C),
    surfaceContainer = Color.White, surfaceContainerLow = Color.White,
    surfaceContainerHigh = Color(0xFFE9EBF2), surfaceContainerHighest = Color(0xFFE9EBF2),
    outline = Color(0xFF5E6373), outlineVariant = Color(0xFFDADCE6),
    tertiary = Color(0xFF0A7D50), error = Color(0xFFC42F35),
)

@Composable
fun PrismTheme(content: @Composable () -> Unit) =
    MaterialTheme(if (isSystemInDarkTheme()) Dark else Light, content = content)
