package io.github.namasteindia.prismrelay

import android.content.Intent
import android.provider.Settings.ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS
import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.systemBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

private const val PAGES = 6

/** Shown at the first start, and again from the settings. */
@Composable
fun Tutorial(act: Actions, onDone: () -> Unit) {
    var page by rememberSaveable { mutableIntStateOf(0) }
    BackHandler(page > 0) { page-- }
    Surface(Modifier.fillMaxSize()) {
        Column(Modifier.systemBarsPadding().imePadding().padding(horizontal = 22.dp)) {
            Row(Modifier.fillMaxWidth().height(56.dp), verticalAlignment = Alignment.CenterVertically) {
                Row(Modifier.weight(1f), Arrangement.spacedBy(5.dp)) {
                    repeat(PAGES) {
                        Box(
                            Modifier.width(if (it == page) 20.dp else 7.dp).height(7.dp).clip(CircleShape)
                                .background(if (it == page) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.outlineVariant),
                        )
                    }
                }
                if (page < PAGES - 1) TextButton(onDone) { Text(stringResource(R.string.skip)) }
            }
            AnimatedContent(page, Modifier.weight(1f), label = "tutorial") { n ->
                Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(vertical = 12.dp), Arrangement.spacedBy(14.dp)) {
                    when (n) {
                        0 -> Welcome()
                        1 -> Ways()
                        2 -> Private()
                        3 -> Relay()
                        4 -> Background(act)
                        else -> Ready()
                    }
                }
            }
            Row(Modifier.padding(vertical = 14.dp), Arrangement.spacedBy(10.dp)) {
                if (page > 0) MainButton(stringResource(R.string.back), Modifier.weight(1f), quiet = true) { page-- }
                val next = when {
                    page == PAGES - 1 -> R.string.start
                    page == 3 && Downloads.settings.relayAddress.isBlank() -> R.string.later
                    else -> R.string.next
                }
                MainButton(stringResource(next), Modifier.weight(1.4f)) { if (page == PAGES - 1) onDone() else page++ }
            }
        }
    }
}

@Composable
private fun Head(title: Int, text: Int) {
    Text(stringResource(title), fontSize = 28.sp, lineHeight = 34.sp, fontWeight = FontWeight.SemiBold, letterSpacing = (-.6).sp)
    Text(stringResource(text), color = muted, fontSize = 15.sp, lineHeight = 22.sp)
}

@Composable
private fun Welcome() {
    Spacer(Modifier.height(50.dp))
    Logo(96.dp)
    Spacer(Modifier.height(10.dp))
    Head(R.string.t_welcome, R.string.t_welcome_text)
    Hint(stringResource(R.string.based_on))
}

@Composable
private fun Ways() {
    Head(R.string.t_ways, R.string.t_ways_text)
    ListPanel {
        Line(R.drawable.ic_external, stringResource(R.string.t_share), stringResource(R.string.t_share_text))
        Line(R.drawable.ic_plus, stringResource(R.string.t_paste), stringResource(R.string.t_paste_text))
        Line(R.drawable.ic_browser, stringResource(R.string.t_browse), stringResource(R.string.t_browse_text))
    }
    Hint(stringResource(R.string.t_ways_hint))
}

@Composable
private fun Private() {
    Head(R.string.t_private, R.string.t_private_text)
    ShieldChoices()
    Hint(stringResource(R.string.pages_direct))
}

@Composable
private fun Relay() {
    var guide by rememberSaveable { mutableStateOf(false) }
    Head(R.string.t_relay, R.string.t_relay_text)
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Chip(stringResource(R.string.have_worker), !guide) { guide = false }
        Chip(stringResource(R.string.need_worker), guide) { guide = true }
    }
    if (guide) Panel { WorkerGuide() } else Hint(stringResource(R.string.have_worker_text))
    Panel { WorkerFields() }
}

@Composable
private fun Background(act: Actions) {
    val c = LocalContext.current
    Head(R.string.t_background, R.string.t_background_text)
    Panel {
        Column(verticalArrangement = Arrangement.spacedBy(18.dp)) {
            Step(1, R.string.t_notify, R.string.t_notify_button, R.drawable.ic_bell) { act.askNotifications() }
            Step(2, R.string.t_battery, R.string.t_battery_button, R.drawable.ic_bolt) {
                runCatching { c.startActivity(Intent(ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS)) }
            }
        }
    }
}

@Composable
private fun Ready() {
    val c = LocalContext.current
    Spacer(Modifier.height(30.dp))
    Box(Modifier.size(84.dp).clip(CircleShape).background(MaterialTheme.colorScheme.secondaryContainer), Alignment.Center) {
        Glyph(R.drawable.ic_check, size = 40.dp, tint = MaterialTheme.colorScheme.primary)
    }
    Head(R.string.t_ready, R.string.t_ready_text)
    ListPanel {
        Line(R.drawable.ic_grid, stringResource(R.string.t_widget), stringResource(R.string.t_widget_text), { Widget.pin(c) })
        Line(R.drawable.ic_proxy, stringResource(R.string.t_tile), stringResource(R.string.t_tile_text))
        Line(R.drawable.ic_settings, stringResource(R.string.t_again), stringResource(R.string.t_again_text))
    }
}
