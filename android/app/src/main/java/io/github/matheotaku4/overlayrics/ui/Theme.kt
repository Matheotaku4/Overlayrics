package io.github.matheotaku4.overlayrics.ui

import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.sp

// Palette du site Overlayrics : encre profonde et blanc cassé.
val Ink = Color(0xFF0A0A12)
val InkSurface = Color(0xFF12121E)
val InkRaised = Color(0xFF1B1B2B)
val Cream = Color(0xFFF4F1E8)
val CreamDim = Color(0xFFA7A5B8)
val OutlineDark = Color(0xFF2B2B40)
val AccentGreen = Color(0xFF8CE99A)
val AccentRed = Color(0xFFFF8A80)

private val OverlayricsColors = darkColorScheme(
    primary = Cream,
    onPrimary = Ink,
    primaryContainer = Color(0xFF2C2C42),
    onPrimaryContainer = Cream,
    secondary = Color(0xFFC9C6D6),
    onSecondary = Ink,
    secondaryContainer = InkRaised,
    onSecondaryContainer = Cream,
    background = Ink,
    onBackground = Cream,
    surface = Ink,
    onSurface = Cream,
    surfaceVariant = InkRaised,
    onSurfaceVariant = CreamDim,
    outline = OutlineDark,
    outlineVariant = Color(0xFF202032),
    error = AccentRed,
    onError = Ink,
    surfaceContainer = InkSurface,
    surfaceContainerLow = InkSurface,
    surfaceContainerHigh = InkRaised,
)

private val OverlayricsTypography = Typography(
    headlineMedium = TextStyle(
        fontFamily = FontFamily.SansSerif,
        fontWeight = FontWeight.Bold,
        fontSize = 28.sp,
        letterSpacing = (-0.6).sp,
    ),
    titleLarge = TextStyle(
        fontFamily = FontFamily.SansSerif,
        fontWeight = FontWeight.SemiBold,
        fontSize = 20.sp,
        letterSpacing = (-0.2).sp,
    ),
    titleMedium = TextStyle(
        fontFamily = FontFamily.SansSerif,
        fontWeight = FontWeight.SemiBold,
        fontSize = 15.sp,
    ),
    bodyLarge = TextStyle(
        fontFamily = FontFamily.SansSerif,
        fontWeight = FontWeight.Normal,
        fontSize = 15.sp,
        lineHeight = 21.sp,
    ),
    bodyMedium = TextStyle(
        fontFamily = FontFamily.SansSerif,
        fontWeight = FontWeight.Normal,
        fontSize = 14.sp,
        lineHeight = 20.sp,
    ),
    bodySmall = TextStyle(
        fontFamily = FontFamily.SansSerif,
        fontWeight = FontWeight.Normal,
        fontSize = 12.sp,
        lineHeight = 17.sp,
    ),
    labelLarge = TextStyle(
        fontFamily = FontFamily.SansSerif,
        fontWeight = FontWeight.Medium,
        fontSize = 14.sp,
    ),
    labelMedium = TextStyle(
        fontFamily = FontFamily.SansSerif,
        fontWeight = FontWeight.Medium,
        fontSize = 12.sp,
    ),
)

@Composable
fun OverlayricsTheme(content: @Composable () -> Unit) {
    MaterialTheme(
        colorScheme = OverlayricsColors,
        typography = OverlayricsTypography,
        content = content,
    )
}
