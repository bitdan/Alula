package io.github.bitdan.alula.ui

import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.sp
import io.github.bitdan.alula.sync.ColorChoice
import io.github.bitdan.alula.sync.PairedSettings
import io.github.bitdan.alula.sync.TextSize

/** The colors of Alula, the same as in the app before this one. */
@Immutable
data class Palette(
    val background: Color,
    /** Behind cards that lie on [surface]. */
    val grouped: Color,
    val surface: Color,
    val card: Color,
    val bubble: Color,
    val border: Color,
    val text: Color,
    val muted: Color,
    val accent: Color,
    val onAccent: Color,
    /** The one main button of a screen. */
    val primary: Color,
    val onPrimary: Color,
    val code: Color,
    val selected: Color,
    val danger: Color,
    val warning: Color,
    val ok: Color,
    /** Only for pull requests, where everyone knows it. */
    val merged: Color,
)

private val Light = Palette(
    background = Color(0xffffffff),
    grouped = Color(0xfff2f2f0),
    surface = Color(0xffffffff),
    card = Color(0xfff5f5f4),
    bubble = Color(0xffe9eefb),
    border = Color(0xffdededb),
    text = Color(0xff1c1c1a),
    muted = Color(0xff6b6b66),
    accent = Color(0xff2f5fd0),
    onAccent = Color(0xffffffff),
    primary = Color(0xff1c1c1a),
    onPrimary = Color(0xffffffff),
    code = Color(0xfff0f0ee),
    selected = Color(0xffe3e8f5),
    danger = Color(0xffb3261e),
    warning = Color(0xffa86500),
    ok = Color(0xff2b7a3f),
    merged = Color(0xff7a45c0),
)

private val Dark = Palette(
    background = Color(0xff161615),
    grouped = Color(0xff1a1a18),
    surface = Color(0xff282826),
    card = Color(0xff222220),
    bubble = Color(0xff26324d),
    border = Color(0xff373734),
    text = Color(0xffececea),
    muted = Color(0xffa0a09a),
    accent = Color(0xff7ea2f5),
    onAccent = Color(0xff10182b),
    primary = Color(0xffececea),
    onPrimary = Color(0xff161615),
    code = Color(0xff262624),
    selected = Color(0xff2b3347),
    danger = Color(0xfff2867e),
    warning = Color(0xffe5ae4a),
    ok = Color(0xff7ecb91),
    merged = Color(0xffc0a0f5),
)

/** Material spreads its letters, which neither Chinese nor long texts need. */
private val Letters = Typography().run {
    copy(bodyLarge = bodyLarge.copy(letterSpacing = 0.sp), bodyMedium = bodyMedium.copy(letterSpacing = 0.sp), labelLarge = labelLarge.copy(letterSpacing = 0.sp))
}

private val LocalPalette = staticCompositionLocalOf { Light }

val palette: Palette
    @Composable get() = LocalPalette.current

@Composable
fun isDark(choice: ColorChoice): Boolean = if (choice == ColorChoice.System) isSystemInDarkTheme() else choice == ColorChoice.Dark

/** On top of what the user has set for the whole device. */
private fun scaleOf(size: TextSize) = when (size) {
    TextSize.Usual -> 1f
    TextSize.Large -> 1.15f
    TextSize.Largest -> 1.3f
}

@Composable
fun AlulaTheme(settings: PairedSettings, content: @Composable () -> Unit) {
    val isDark = isDark(settings.colors)
    val colors = if (isDark) Dark else Light
    val base = if (isDark) darkColorScheme() else lightColorScheme()
    val scheme = base.copy(
        primary = colors.accent,
        onPrimary = colors.onAccent,
        background = colors.background,
        onBackground = colors.text,
        surface = colors.background,
        onSurface = colors.text,
        onSurfaceVariant = colors.muted,
        surfaceContainerLow = colors.grouped,
        surfaceContainerHigh = colors.surface,
        outline = colors.border,
        error = colors.danger,
    )
    val density = LocalDensity.current
    CompositionLocalProvider(LocalPalette provides colors, LocalDensity provides Density(density.density, density.fontScale * scaleOf(settings.textSize))) { MaterialTheme(scheme, typography = Letters, content = content) }
}
