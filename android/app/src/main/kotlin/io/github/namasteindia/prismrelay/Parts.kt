package io.github.namasteindia.prismrelay

import androidx.annotation.DrawableRes
import androidx.annotation.StringRes
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.requiredSize
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.systemBars
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

// The pieces all screens are made of.

val muted @Composable get() = MaterialTheme.colorScheme.onSurfaceVariant
val card @Composable get() = MaterialTheme.colorScheme.surfaceContainer
val card2 @Composable get() = MaterialTheme.colorScheme.surfaceContainerHigh

/** The gradient of a progress bar. */
val Flow = Brush.horizontalGradient(listOf(Color(0xFF7C78FF), Color(0xFF46A8FF)))

@Composable
fun Glyph(@DrawableRes icon: Int, label: String? = null, size: Dp = 22.dp, tint: Color? = null) =
    if (tint == null) Icon(painterResource(icon), label, Modifier.size(size)) else Icon(painterResource(icon), label, Modifier.size(size), tint)

@Composable
fun Logo(size: Dp) = Box(Modifier.size(size).clip(RoundedCornerShape(size * .23f)).background(Color.White), Alignment.Center) {
    Image(painterResource(R.drawable.ic_launcher_foreground), null, Modifier.requiredSize(size * 1.55f))
}

/** Opens the settings. */
val LocalSettings = staticCompositionLocalOf<() -> Unit> { {} }

/** What the phone's bars cover, for lists that reach under them. */
@Composable
fun systemBars() = WindowInsets.systemBars.asPaddingValues()

/** A tab's heading. */
@Composable
fun Title(@StringRes text: Int, logo: Boolean = false, actions: @Composable RowScope.() -> Unit = {}) = Row(
    Modifier.fillMaxWidth().height(60.dp),
    verticalAlignment = Alignment.CenterVertically,
) {
    if (logo) {
        Logo(32.dp)
        Spacer(Modifier.width(10.dp))
    }
    Text(stringResource(text), Modifier.weight(1f), fontSize = 22.sp, fontWeight = FontWeight.SemiBold, letterSpacing = (-.4).sp)
    actions()
    IconButton(LocalSettings.current) { Glyph(R.drawable.ic_settings, stringResource(R.string.tab_settings)) }
}

/** What stands where a list has nothing to show. */
@Composable
fun Empty(@DrawableRes icon: Int, title: String, text: String?, top: Int = 96) =
    Column(Modifier.fillMaxWidth().padding(top = top.dp, bottom = 16.dp), horizontalAlignment = Alignment.CenterHorizontally) {
        Box(Modifier.size(76.dp).clip(CircleShape).background(MaterialTheme.colorScheme.secondaryContainer), Alignment.Center) {
            Glyph(icon, size = 32.dp, tint = MaterialTheme.colorScheme.primary)
        }
        Text(title, Modifier.padding(top = 18.dp, bottom = 6.dp), fontSize = 18.sp, fontWeight = FontWeight.SemiBold)
        if (text != null) Text(text, Modifier.width(270.dp), color = muted, textAlign = TextAlign.Center)
    }

/** The heading of a page with a way back. */
@Composable
fun BackTitle(text: String, onBack: () -> Unit, actions: @Composable RowScope.() -> Unit = {}) = Row(
    Modifier.fillMaxWidth().height(60.dp),
    verticalAlignment = Alignment.CenterVertically,
) {
    IconButton(onBack, Modifier.size(40.dp)) { Glyph(R.drawable.ic_arrow_left, stringResource(R.string.back)) }
    Spacer(Modifier.width(4.dp))
    Text(text, Modifier.weight(1f), fontSize = 18.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
    actions()
}

@Composable
fun Heading(@StringRes text: Int) = Text(
    stringResource(text), Modifier.padding(start = 2.dp, top = 8.dp), muted, fontSize = 13.sp, fontWeight = FontWeight.SemiBold,
)

@Composable
fun Panel(modifier: Modifier = Modifier, color: Color = card, padding: Dp = 16.dp, content: @Composable ColumnScope.() -> Unit) =
    Column(modifier.fillMaxWidth().clip(RoundedCornerShape(20.dp)).background(color).padding(padding), content = content)

/** A panel of [Line]s and [Choice]s. */
@Composable
fun ListPanel(content: @Composable ColumnScope.() -> Unit) =
    Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(20.dp)).background(card).padding(vertical = 6.dp), content = content)

@Composable
fun Line(
    @DrawableRes icon: Int,
    name: String,
    text: String? = null,
    onClick: (() -> Unit)? = null,
    end: @Composable () -> Unit = { if (onClick != null) Glyph(R.drawable.ic_chevron_right, size = 18.dp, tint = MaterialTheme.colorScheme.primary) },
) = Row(
    (if (onClick != null) Modifier.clickable(onClick = onClick) else Modifier).fillMaxWidth().heightIn(56.dp).padding(horizontal = 16.dp, vertical = 9.dp),
    verticalAlignment = Alignment.CenterVertically,
    horizontalArrangement = Arrangement.spacedBy(14.dp),
) {
    Glyph(icon, tint = MaterialTheme.colorScheme.primary)
    Column(Modifier.weight(1f)) {
        Text(name, fontWeight = FontWeight.Medium)
        if (text != null) Text(text, color = muted, fontSize = 12.5.sp, lineHeight = 17.sp)
    }
    end()
}

@Composable
fun Toggle(on: Boolean, onChange: (Boolean) -> Unit) = Switch(
    on, onChange,
    colors = SwitchDefaults.colors(
        checkedTrackColor = MaterialTheme.colorScheme.primaryContainer, checkedThumbColor = Color.White,
        uncheckedTrackColor = card2, uncheckedBorderColor = Color.Transparent, uncheckedThumbColor = MaterialTheme.colorScheme.outline,
    ),
)

@Composable
fun Choice(@DrawableRes icon: Int, @StringRes name: Int, @StringRes text: Int, on: Boolean, onChange: (Boolean) -> Unit) =
    Line(icon, stringResource(name), stringResource(text), { onChange(!on) }) { Toggle(on, onChange) }

@Composable
fun MainButton(
    text: String,
    modifier: Modifier = Modifier,
    @DrawableRes icon: Int? = null,
    enabled: Boolean = true,
    quiet: Boolean = false,
    onClick: () -> Unit,
) = Button(
    onClick,
    modifier.height(50.dp),
    enabled,
    colors = if (quiet) {
        ButtonDefaults.buttonColors(card2, MaterialTheme.colorScheme.onSurface)
    } else {
        ButtonDefaults.buttonColors(MaterialTheme.colorScheme.primaryContainer, MaterialTheme.colorScheme.onPrimaryContainer)
    },
) {
    if (icon != null) {
        Glyph(icon, size = 20.dp)
        Spacer(Modifier.width(8.dp))
    }
    Text(text, fontSize = 15.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
}

@Composable
fun Chip(text: String, on: Boolean, onClick: () -> Unit) = Box(
    Modifier.height(34.dp).clip(RoundedCornerShape(10.dp))
        .then(
            if (on) Modifier.background(MaterialTheme.colorScheme.secondaryContainer)
            else Modifier.border(1.dp, MaterialTheme.colorScheme.outlineVariant, RoundedCornerShape(10.dp)),
        )
        .clickable(onClick = onClick).padding(horizontal = 13.dp),
    Alignment.Center,
) {
    Text(text, color = if (on) MaterialTheme.colorScheme.onSecondaryContainer else muted, fontSize = 13.sp, fontWeight = FontWeight.Medium, maxLines = 1)
}

@Composable
fun Bar(fraction: Float, modifier: Modifier = Modifier, height: Dp = 4.dp, fill: Brush = Flow) = Box(
    modifier.fillMaxWidth().height(height).clip(CircleShape).background(card2),
) { Box(Modifier.fillMaxWidth(fraction).fillMaxHeight().clip(CircleShape).background(fill)) }

@Composable
fun Dot(color: Color) = Box(Modifier.size(8.dp).clip(CircleShape).background(color))

@Composable
fun Hint(text: String, modifier: Modifier = Modifier) = Text(text, modifier, muted, fontSize = 13.sp, lineHeight = 18.sp)

@Composable
fun Field(
    value: String,
    onChange: (String) -> Unit,
    @StringRes label: Int,
    secret: Boolean = false,
    error: String? = null,
) = OutlinedTextField(
    value, onChange, Modifier.fillMaxWidth(),
    label = { Text(stringResource(label)) },
    isError = error != null,
    supportingText = error?.let { { Text(it) } },
    visualTransformation = if (secret) PasswordVisualTransformation() else VisualTransformation.None,
    keyboardOptions = KeyboardOptions(autoCorrectEnabled = false, keyboardType = if (secret) KeyboardType.Password else KeyboardType.Uri),
    singleLine = true,
    shape = RoundedCornerShape(14.dp),
)

/** The file type's tile, as in the Windows app. */
@Composable
fun FileTile(name: String) {
    val (icon, tint) = when (name.substringAfterLast('.', "").lowercase()) {
        "mp4", "mkv", "webm", "mov", "avi", "m4v", "ts", "m3u8", "mpd" -> R.drawable.ic_file_video to Color(0xFF8B7BFF)
        "mp3", "flac", "m4a", "ogg", "opus", "wav", "aac" -> R.drawable.ic_file_audio to Color(0xFFFF7F8F)
        "jpg", "jpeg", "png", "gif", "webp", "svg", "heic", "avif" -> R.drawable.ic_file_image to Color(0xFF2ED3A9)
        "zip", "rar", "7z", "gz", "xz", "zst", "tar", "bz2" -> R.drawable.ic_file_archive to Color(0xFFF2C14E)
        "pdf" -> R.drawable.ic_file_pdf to Color(0xFFFF6B5E)
        "doc", "docx", "txt", "md", "xls", "xlsx", "csv", "ppt", "pptx", "epub" -> R.drawable.ic_file_document to Color(0xFF46A8FF)
        "apk", "apks", "xapk", "aab" -> R.drawable.ic_file_android to Color(0xFF4CC97F)
        "iso", "img", "dmg" -> R.drawable.ic_disk_image to Color(0xFF7F9CC0)
        else -> R.drawable.ic_file to Color(0xFF80859A)
    }
    Tile(icon, tint)
}

@Composable
fun Tile(@DrawableRes icon: Int, tint: Color) = Box(
    Modifier.size(42.dp).clip(RoundedCornerShape(12.dp))
        .background(Brush.verticalGradient(listOf(lerp(tint, Color.White, .12f), lerp(tint, Color.Black, .26f), lerp(tint, Color.Black, .42f))))
        .border(1.dp, Brush.verticalGradient(listOf(Color.White.copy(.3f), Color.Transparent)), RoundedCornerShape(12.dp)),
    Alignment.Center,
) { Glyph(icon, tint = Color.White) }
