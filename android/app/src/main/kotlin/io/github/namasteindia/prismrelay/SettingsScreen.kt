package io.github.namasteindia.prismrelay

import android.app.TimePickerDialog
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.provider.Settings.ACTION_APP_NOTIFICATION_SETTINGS
import android.provider.Settings.ACTION_REQUEST_SCHEDULE_EXACT_ALARM
import android.provider.Settings.EXTRA_APP_PACKAGE
import android.text.format.DateFormat
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import java.time.DayOfWeek
import java.time.format.TextStyle
import java.util.Locale

const val REPOSITORY = "https://github.com/NamasteIndia/prism-relay"

@Composable
fun SettingsScreen(onBack: () -> Unit, onPage: (String) -> Unit) {
    val c = LocalContext.current
    Page(stringResource(R.string.tab_settings), onBack) {
        val dark = isDark()
        ListPanel {
            Line(
                R.drawable.ic_moon, stringResource(R.string.dark_theme),
                stringResource(if (Prefs.theme == "system") R.string.theme_follows else R.string.theme_chosen),
                { Prefs.theme = "system" },
            ) { Toggle(dark) { Prefs.theme = if (it) "dark" else "light" } }
            Line(R.drawable.ic_tag, stringResource(R.string.accent)) {
                Row(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                    Accents.forEachIndexed { n, color ->
                        val name = stringResource(R.string.accent_n, n + 1)
                        Box(
                            Modifier.size(30.dp).clip(CircleShape).clickable { Prefs.accent = n }.semantics { contentDescription = name }
                                .then(if (Prefs.accent == n) Modifier.border(2.dp, MaterialTheme.colorScheme.primary, CircleShape) else Modifier)
                                .padding(5.dp).clip(CircleShape).background(color),
                        )
                    }
                }
            }
        }
        ListPanel {
            Line(R.drawable.ic_download, stringResource(R.string.rules), stringResource(R.string.rules_text), { onPage("rules") })
            Line(R.drawable.ic_shield, stringResource(R.string.private_browser), stringResource(R.string.private_browser_text), { onPage("browser") })
            Line(R.drawable.ic_bell, stringResource(R.string.notifications), stringResource(R.string.notifications_text), {
                c.startActivity(Intent(ACTION_APP_NOTIFICATION_SETTINGS).putExtra(EXTRA_APP_PACKAGE, c.packageName))
            })
            Line(R.drawable.ic_star, stringResource(R.string.tutorial), stringResource(R.string.tutorial_text), { Prefs.tutorialSeen = false })
            Line(R.drawable.ic_info, stringResource(R.string.about), stringResource(R.string.about_text), { onPage("about") })
        }
        UpdateBanner()
        UpdateSettings()
    }
}

/** When and how fast to download. */
@Composable
fun RulesScreen(items: List<Item>, onBack: () -> Unit) = Page(stringResource(R.string.rules), onBack) {
    val set = Downloads.settings
    Heading(R.string.when_to_download)
    ListPanel {
        Choice(R.drawable.ic_globe, R.string.only_wifi, R.string.only_wifi_text, set.wifiOnly) { Downloads.save(set.copy(wifiOnly = it)) }
        Choice(R.drawable.ic_bolt, R.string.only_charging, R.string.only_charging_text, set.chargingOnly) { Downloads.save(set.copy(chargingOnly = it)) }
    }
    Heading(R.string.night_downloads)
    Panel {
        val c = LocalContext.current
        fun choose(now: Int, done: (Int) -> Unit) =
            TimePickerDialog(c, { _, h, m -> done(h * 60 + m) }, now / 60, now % 60, DateFormat.is24HourFormat(c)).show()
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            Chip(clock(set.nightFrom), false) { choose(set.nightFrom) { Downloads.save(set.copy(nightFrom = it)) } }
            Text(stringResource(R.string.to))
            Chip(clock(set.nightTo), false) { choose(set.nightTo) { Downloads.save(set.copy(nightTo = it)) } }
        }
        Row(Modifier.padding(vertical = 14.dp), Arrangement.spacedBy(7.dp)) {
            for (day in DayOfWeek.entries) {
                val bit = 1 shl (day.value - 1)
                val on = set.nightDays and bit != 0
                val name = day.getDisplayName(TextStyle.FULL, Locale.getDefault())
                Box(
                    Modifier.weight(1f).height(36.dp).clip(CircleShape).background(if (on) MaterialTheme.colorScheme.primaryContainer else card2)
                        .toggleable(on) { Downloads.save(set.copy(nightDays = set.nightDays xor bit)) }.semantics { contentDescription = name },
                    Alignment.Center,
                ) {
                    Text(
                        day.getDisplayName(TextStyle.NARROW, Locale.getDefault()), fontSize = 13.sp, fontWeight = FontWeight.SemiBold,
                        color = if (on) MaterialTheme.colorScheme.onPrimaryContainer else muted,
                    )
                }
            }
        }
        val waiting = items.filter { it.active && it.waitsFor == "night" }
        Hint(
            if (waiting.isEmpty()) stringResource(R.string.night_text)
            else pluralStringResource(R.plurals.night_waiting, waiting.size, waiting.size),
        )
        if (Build.VERSION.SDK_INT >= 31 && !Night.mayWake(c)) {
            Hint(stringResource(R.string.night_alarm), Modifier.padding(top = 10.dp))
            TextButton({
                runCatching { c.startActivity(Intent(ACTION_REQUEST_SCHEDULE_EXACT_ALARM, Uri.parse("package:${c.packageName}"))) }
            }) { Text(stringResource(R.string.night_alarm_button)) }
        }
    }
    ListPanel {
        Choice(R.drawable.ic_moon, R.string.only_night, R.string.only_night_text, set.nightOnly) { Downloads.save(set.copy(nightOnly = it)) }
    }
    Heading(R.string.speed_limit)
    Panel {
        // 0 to 50 MB/s; 0 is no limit.
        var mb by remember { mutableFloatStateOf(set.speedLimit / 1_000_000f) }
        Row(verticalAlignment = Alignment.Bottom, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            val whole = mb.toInt()
            Text(
                if (whole == 0) stringResource(R.string.no_limit) else "$whole",
                fontSize = 32.sp, lineHeight = 36.sp, fontWeight = FontWeight.SemiBold, letterSpacing = (-.8).sp,
            )
            if (whole > 0) Text("MB/s", Modifier.padding(bottom = 5.dp), muted, fontSize = 13.sp)
        }
        Slider(
            mb, { mb = it }, valueRange = 0f..50f,
            onValueChangeFinished = { Downloads.save(Downloads.settings.copy(speedLimit = mb.toInt() * 1_000_000L)) },
            colors = SliderDefaults.colors(
                thumbColor = MaterialTheme.colorScheme.primary, activeTrackColor = MaterialTheme.colorScheme.primaryContainer, inactiveTrackColor = card2,
            ),
        )
    }
    Heading(R.string.connections_each)
    Panel {
        Row(Modifier.horizontalScroll(rememberScrollState()), Arrangement.spacedBy(8.dp)) {
            for (n in Connections) {
                Chip(if (n == 0) stringResource(R.string.automatic) else "$n", set.connections == n) { Downloads.save(set.copy(connections = n)) }
            }
        }
        Hint(stringResource(R.string.connections_text), Modifier.padding(top = 10.dp))
    }
    Hint(stringResource(R.string.saved_in))
}

@Composable
fun AboutScreen(onBack: () -> Unit) = Page(stringResource(R.string.about), onBack) {
    val c = LocalContext.current
    Row(Modifier.padding(vertical = 8.dp), Arrangement.spacedBy(14.dp), Alignment.CenterVertically) {
        Logo(60.dp)
        Column {
            Text("Prism Relay", fontSize = 20.sp, fontWeight = FontWeight.SemiBold)
            Hint(stringResource(R.string.version, BuildConfig.VERSION_NAME))
        }
    }
    Panel { Text(stringResource(R.string.credits)) }
    ListPanel {
        Line(R.drawable.ic_external, stringResource(R.string.source), "GitHub", { browse(c, REPOSITORY) })
        Line(R.drawable.ic_external, stringResource(R.string.original), "FortoGraphy/prism-download-manager", {
            browse(c, "https://github.com/FortoGraphy/prism-download-manager")
        })
    }
    Hint(stringResource(R.string.licences))
}
