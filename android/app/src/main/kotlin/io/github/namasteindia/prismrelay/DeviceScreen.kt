package io.github.namasteindia.prismrelay

import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.provider.Settings.ACTION_VPN_SETTINGS
import androidx.compose.animation.animateColorAsState
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Checkbox
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.graphics.drawable.toBitmap
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

@Composable
fun DeviceScreen(padding: PaddingValues, act: Actions, onApps: () -> Unit) {
    val c = LocalContext.current
    val set = Downloads.settings
    var servers by remember { mutableStateOf(Downloads.servers()) }
    var adding by remember { mutableStateOf(false) }
    val now = Device.now
    val on = now.state == "on"
    val off = now.state == "off" || now.state == "failed" && Device.port == null
    // A change of the server, the apps or the switch takes hold at once.
    fun again() { if (!off) act.device(true) }
    Column(
        Modifier.fillMaxSize().padding(padding).verticalScroll(rememberScrollState()).padding(horizontal = 16.dp).padding(bottom = 20.dp),
        Arrangement.spacedBy(12.dp),
    ) {
        Title(R.string.whole_device)
        Column(Modifier.fillMaxWidth().padding(vertical = 14.dp), horizontalAlignment = Alignment.CenterHorizontally) {
            val ring by animateColorAsState(if (on) MaterialTheme.colorScheme.secondaryContainer else MaterialTheme.colorScheme.surface, label = "ring")
            val name = stringResource(if (off) R.string.turn_on else R.string.turn_off)
            Box(Modifier.size(162.dp).clip(CircleShape).background(ring), Alignment.Center) {
                Box(
                    Modifier.size(138.dp).clip(CircleShape).background(if (on) MaterialTheme.colorScheme.primaryContainer else card2)
                        .clickable { if (servers.isEmpty()) adding = true else act.device(off) }
                        .semantics { contentDescription = name },
                    Alignment.Center,
                ) {
                    Glyph(
                        R.drawable.ic_power, size = 54.dp,
                        tint = if (on) MaterialTheme.colorScheme.onPrimaryContainer else if (off) MaterialTheme.colorScheme.outline else MaterialTheme.colorScheme.primary,
                    )
                }
            }
            Text(
                stringResource(
                    when (now.state) {
                        "on" -> R.string.connected
                        "connecting" -> R.string.connecting
                        "failed" -> R.string.not_connected
                        else -> R.string.off
                    },
                ),
                Modifier.padding(top = 8.dp), fontSize = 21.sp, fontWeight = FontWeight.SemiBold,
            )
            Text(
                when {
                    on -> listOfNotNull(formatTime(now.seconds), now.pingMs?.let { stringResource(R.string.ms, it) }).joinToString(", ")
                    now.state == "connecting" -> stringResource(R.string.checking_server)
                    now.state == "failed" && !off -> stringResource(R.string.internet_blocked)
                    now.state == "failed" -> now.error ?: stringResource(R.string.not_connected)
                    servers.isEmpty() -> stringResource(R.string.add_server_first)
                    else -> stringResource(R.string.tap_to_connect)
                },
                Modifier.padding(top = 4.dp, start = 24.dp, end = 24.dp), muted, fontSize = 13.5.sp, textAlign = TextAlign.Center, maxLines = 4, overflow = TextOverflow.Ellipsis,
            )
        }
        Heading(R.string.server)
        if (servers.isEmpty()) Hint(stringResource(R.string.no_servers))
        servers.forEachIndexed { n, s ->
            ServerRow(s, n == set.server.coerceIn(servers.indices), {
                if (n != set.server) {
                    Downloads.save(set.copy(server = n))
                    again()
                }
            }) {
                Downloads.removeServer(n)
                servers = Downloads.servers()
                if (servers.isEmpty()) act.device(false) else if (n == set.server) again()
            }
        }
        MainButton(stringResource(R.string.add_server), Modifier.fillMaxWidth(), R.drawable.ic_plus, quiet = true) { adding = true }
        ListPanel {
            val left = Prefs.outside.size
            Line(R.drawable.ic_programs, stringResource(R.string.apps_that_use_it), if (left == 0) stringResource(R.string.all_apps) else stringResource(R.string.all_but, left), onApps)
            Choice(R.drawable.ic_shield, R.string.kill_switch, R.string.kill_switch_text, set.killSwitch) { Downloads.save(set.copy(killSwitch = it)) }
            Line(R.drawable.ic_lock, stringResource(R.string.always_on), stringResource(R.string.always_on_text), { runCatching { c.startActivity(Intent(ACTION_VPN_SETTINGS)) } })
        }
        Hint(stringResource(R.string.device_note))
    }
    if (adding) {
        AddServer({ adding = false }) {
            val before = servers.getOrNull(set.server)
            servers = Downloads.servers()
            adding = false
            if (servers.getOrNull(Downloads.settings.server) != before) again()
        }
    }
}

@Composable
private fun ServerRow(s: Server, on: Boolean, onClick: () -> Unit, onRemove: () -> Unit) {
    val shape = RoundedCornerShape(14.dp)
    Row(
        Modifier.fillMaxWidth().heightIn(58.dp).clip(shape)
            .then(
                if (on) Modifier.background(MaterialTheme.colorScheme.secondaryContainer).border(1.5.dp, MaterialTheme.colorScheme.primary, shape)
                else Modifier.background(card),
            )
            .clickable(onClick = onClick).padding(start = 14.dp, top = 6.dp, bottom = 6.dp),
        Arrangement.spacedBy(12.dp), Alignment.CenterVertically,
    ) {
        Glyph(R.drawable.ic_globe, tint = MaterialTheme.colorScheme.primary)
        Column(Modifier.weight(1f)) {
            Text(s.name.ifEmpty { s.address }, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Hint("${s.kind}, ${s.address}")
        }
        IconButton(onRemove) { Glyph(R.drawable.ic_close, stringResource(R.string.remove_server), 18.dp) }
    }
}

@Composable
private fun AddServer(onClose: () -> Unit, onAdded: () -> Unit) {
    val c = LocalContext.current
    var text by remember { mutableStateOf("") }
    var error by remember { mutableStateOf<String?>(null) }
    AlertDialog(
        onClose,
        {
            TextButton({
                when (val e = Downloads.addServers(text)) {
                    null -> onAdded()
                    "noLinks" -> error = c.getString(R.string.no_links)
                    else -> error = e
                }
            }) { Text(stringResource(R.string.add)) }
        },
        dismissButton = {
            TextButton({
                text = c.getSystemService(ClipboardManager::class.java).primaryClip?.getItemAt(0)?.coerceToText(c)?.toString().orEmpty()
                error = null
            }) { Text(stringResource(R.string.paste)) }
        },
        title = { Text(stringResource(R.string.add_server), fontSize = 18.sp) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                Hint(stringResource(R.string.add_server_text))
                OutlinedTextField(
                    text, { text = it; error = null }, Modifier.fillMaxWidth().heightIn(max = 200.dp),
                    label = { Text(stringResource(R.string.server_link)) },
                    isError = error != null, supportingText = error?.let { { Text(it) } }, shape = RoundedCornerShape(14.dp),
                )
            }
        },
        containerColor = card,
    )
}

private class Installed(val id: String, val name: String, val icon: androidx.compose.ui.graphics.ImageBitmap)

private fun installed(c: Context): List<Installed> {
    val pm = c.packageManager
    return pm.queryIntentActivities(Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LAUNCHER), 0)
        .map { it.activityInfo.applicationInfo }.distinctBy { it.packageName }.filter { it.packageName != c.packageName }
        .map { Installed(it.packageName, pm.getApplicationLabel(it).toString(), pm.getApplicationIcon(it).toBitmap(96, 96).asImageBitmap()) }
        .sortedBy { it.name.lowercase() }
}

/** Which apps go through the server. */
@Composable
fun AppsScreen(act: Actions, onBack: () -> Unit) {
    val c = LocalContext.current
    val apps by produceState<List<Installed>?>(null) { value = withContext(Dispatchers.IO) { installed(c) } }
    val before = remember { Prefs.outside }
    val back = {
        if (Prefs.outside != before && Device.port != null) act.device(true)
        onBack()
    }
    androidx.activity.compose.BackHandler(onBack = back)
    Surface(Modifier.fillMaxSize()) {
        LazyColumn(Modifier.padding(horizontal = 16.dp), contentPadding = systemBars()) {
            item { BackTitle(stringResource(R.string.apps_that_use_it), back) }
            item { Hint(stringResource(R.string.apps_text), Modifier.padding(bottom = 8.dp)) }
            val list = apps
            if (list == null) {
                item { Box(Modifier.fillMaxWidth().height(200.dp), Alignment.Center) { CircularProgressIndicator() } }
            } else {
                items(list, key = { it.id }) { app ->
                    val inside = app.id !in Prefs.outside
                    val change = { Prefs.outside = if (inside) Prefs.outside + app.id else Prefs.outside - app.id }
                    Row(
                        Modifier.fillMaxWidth().clip(RoundedCornerShape(14.dp)).clickable(onClick = change).padding(vertical = 4.dp, horizontal = 4.dp),
                        Arrangement.spacedBy(14.dp), Alignment.CenterVertically,
                    ) {
                        Image(app.icon, null, Modifier.size(36.dp))
                        Text(app.name, Modifier.weight(1f), maxLines = 1, overflow = TextOverflow.Ellipsis)
                        Checkbox(inside, { change() })
                    }
                }
            }
        }
    }
}
