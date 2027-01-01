package io.github.namasteindia.prismrelay

import android.content.ClipData
import android.content.ClipDescription
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.PersistableBundle
import android.widget.Toast
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.consumeWindowInsets
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import java.security.SecureRandom
import java.time.Instant
import java.time.LocalDate
import java.time.ZoneId
import java.time.format.TextStyle
import java.util.Locale
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

fun copy(c: Context, text: String, secret: Boolean = false) {
    val clip = ClipData.newPlainText("Prism Relay", text)
    if (secret) {
        // Android then doesn't show it in its preview.
        clip.description.extras = PersistableBundle().apply { putBoolean("android.content.extra.IS_SENSITIVE", true) }
    }
    c.getSystemService(ClipboardManager::class.java).setPrimaryClip(clip)
    Toast.makeText(c, R.string.copied, Toast.LENGTH_SHORT).show()
}

@Composable
fun RelayScreen(state: State, padding: PaddingValues) {
    val set = Downloads.settings
    val ready = set.relayAddress.isNotBlank()
    // What the Workers answered, by region; "" is the main one.
    var checks by remember { mutableStateOf<Map<String, RelayCheck>>(emptyMap()) }
    var adding by remember { mutableStateOf(false) }
    var pairing by remember { mutableStateOf(false) }
    LaunchedEffect(set.relayUrl, set.relayKey, set.regions) {
        if (!ready) return@LaunchedEffect
        var ask = buildList {
            if (set.relayUrl.isNotBlank()) add("" to set.relayUrl)
            for (r in Regions.all) Regions.address(set, r.id)?.let { add(r.id to it) }
        }
        while (ask.isNotEmpty()) {
            val found = withContext(Dispatchers.IO) { Downloads.checkAll(ask.map { it.second }, set.relayKey) }
            checks = checks + ask.map { it.first }.zip(found)
            // Workers that were only guessed and aren't there are asked once.
            ask = ask.filter { (id, _) -> id.isEmpty() || id in set.regions || checks[id]?.state == "ok" }
            delay(10_000)
        }
    }
    Column(
        Modifier.fillMaxSize().padding(padding).consumeWindowInsets(padding).imePadding()
            .verticalScroll(rememberScrollState()).padding(horizontal = 16.dp).padding(bottom = 20.dp),
        Arrangement.spacedBy(12.dp),
    ) {
        Title(R.string.tab_relay)
        StatusCard(set, ready, checks[set.region])
        if (ready) {
            Heading(R.string.region)
            Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                RegionRow("", stringResource(R.string.near_you), checks[""], set.region.isEmpty() || set.region !in set.regions) {
                    Downloads.save(set.copy(region = ""))
                }
                for (r in Regions.all) {
                    if (r.id !in set.regions && checks[r.id]?.state != "ok") continue
                    RegionRow(r.flag, r.name, checks[r.id], set.region == r.id) {
                        Regions.address(set, r.id)?.let { Downloads.save(set.copy(regions = set.regions + (r.id to it), region = r.id)) }
                    }
                }
                TextButton({ adding = true }) { Text(stringResource(R.string.add_region)) }
            }
            Heading(R.string.carried)
            Carried(state.carried)
        }
        ListPanel { Line(R.drawable.ic_monitor, stringResource(R.string.pair), stringResource(R.string.pair_short), { pairing = true }) }
        Heading(if (ready) R.string.your_worker else R.string.connect_worker)
        Panel { WorkerFields() }
        if (!ready) {
            Heading(R.string.no_worker)
            Panel { WorkerGuide() }
        }
        ListPanel {
            Choice(R.drawable.ic_lock, R.string.relay_strict, R.string.relay_strict_text, set.relayStrict) { Downloads.save(set.copy(relayStrict = it)) }
        }
        Hint(stringResource(R.string.relay_later))
    }
    if (pairing) PairDialog { pairing = false }
    if (adding) AddRegion(checks) { adding = false }
}

@Composable
private fun StatusCard(set: Settings, ready: Boolean, check: RelayCheck?) {
    val on = set.relayOn && ready
    Panel(color = if (on) MaterialTheme.colorScheme.secondaryContainer else card) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(14.dp)) {
            Box(
                Modifier.size(52.dp).clip(CircleShape).background(if (on) MaterialTheme.colorScheme.primaryContainer else card2),
                Alignment.Center,
            ) { Glyph(R.drawable.ic_proxy, size = 26.dp, tint = if (on) MaterialTheme.colorScheme.onPrimaryContainer else muted) }
            Column(Modifier.weight(1f)) {
                Text(
                    stringResource(if (!ready) R.string.relay_not_set else if (on) R.string.relay_is_on else R.string.relay_off_title),
                    fontSize = 18.sp, fontWeight = FontWeight.SemiBold,
                )
                val place = Regions.find(set.region)?.name ?: stringResource(R.string.near_you)
                Hint(
                    when {
                        !ready -> stringResource(R.string.relay_not_set_text)
                        check == null -> place
                        check.state == "ok" -> stringResource(R.string.place_ping, place, check.pingMs ?: 0)
                        else -> verdict(check)
                    },
                )
            }
            if (ready) Toggle(on) { Downloads.save(set.copy(relayOn = it)) }
        }
    }
}

@Composable
private fun RegionRow(flag: String, name: String, check: RelayCheck?, on: Boolean, onClick: () -> Unit) {
    val shape = RoundedCornerShape(14.dp)
    Row(
        Modifier.fillMaxWidth().height(50.dp).clip(shape)
            .then(
                if (on) Modifier.background(MaterialTheme.colorScheme.secondaryContainer).border(1.5.dp, MaterialTheme.colorScheme.primary, shape)
                else Modifier,
            )
            .clickable(onClick = onClick).padding(horizontal = 12.dp),
        Arrangement.spacedBy(12.dp),
        Alignment.CenterVertically,
    ) {
        Box(Modifier.width(26.dp), Alignment.Center) {
            if (flag.isEmpty()) Glyph(R.drawable.ic_globe, tint = MaterialTheme.colorScheme.primary) else Text(flag, fontSize = 20.sp)
        }
        Text(name, Modifier.weight(1f), fontWeight = FontWeight.Medium)
        when {
            check == null -> {}
            check.state == "ok" -> Text(
                stringResource(R.string.ms, check.pingMs ?: 0),
                color = if ((check.pingMs ?: 0) < 300) MaterialTheme.colorScheme.tertiary else Color(0xFFF5B544),
                fontSize = 13.sp, fontWeight = FontWeight.SemiBold,
            )
            else -> Dot(MaterialTheme.colorScheme.error)
        }
    }
}

/** What the relay carried in the last seven days. */
@Composable
private fun Carried(byHour: Map<Long, Long>) = Panel {
    val zone = ZoneId.systemDefault()
    val today = LocalDate.now(zone)
    val days = byHour.entries.groupBy({ Instant.ofEpochSecond(it.key * 3600).atZone(zone).toLocalDate() }, { it.value })
    val week = (6L downTo 0).map { today.minusDays(it).let { d -> d to (days[d]?.sum() ?: 0) } }
    val (number, unit) = sizeParts(LocalContext.current, week.sumOf { it.second })
    Row(verticalAlignment = Alignment.Bottom, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Text(number, fontSize = 32.sp, lineHeight = 36.sp, fontWeight = FontWeight.SemiBold, letterSpacing = (-.8).sp)
        Text(unit, Modifier.padding(bottom = 5.dp), muted, fontSize = 13.sp)
    }
    val most = week.maxOf { it.second }.coerceAtLeast(1)
    Row(Modifier.fillMaxWidth().height(84.dp).padding(top = 10.dp), Arrangement.spacedBy(10.dp)) {
        for ((day, bytes) in week) {
            Column(Modifier.weight(1f).fillMaxHeight(), horizontalAlignment = Alignment.CenterHorizontally) {
                Box(Modifier.weight(1f).fillMaxWidth(), Alignment.BottomCenter) {
                    Box(
                        Modifier.fillMaxWidth().fillMaxHeight((bytes.toFloat() / most).coerceAtLeast(.06f)).clip(RoundedCornerShape(6.dp))
                            .background(if (bytes > 0) MaterialTheme.colorScheme.primaryContainer else card2),
                    )
                }
                Text(day.dayOfWeek.getDisplayName(TextStyle.NARROW, Locale.getDefault()), color = muted, fontSize = 11.sp, lineHeight = 15.sp)
            }
        }
    }
}

@Composable
private fun verdict(c: RelayCheck) = when {
    c.state == "ok" && c.colo != null -> stringResource(R.string.relay_ok_colo, c.pingMs ?: 0, c.colo)
    c.state == "ok" -> stringResource(R.string.relay_ok, c.pingMs ?: 0)
    c.state == "key" -> stringResource(R.string.relay_wrong_key)
    c.state == "address" -> stringResource(R.string.relay_bad_address)
    c.state == "error" -> stringResource(R.string.relay_error, c.error ?: "")
    else -> stringResource(R.string.relay_unreachable)
}

/** Address and key, saved and tried with one button. Also a page of the tutorial. */
@Composable
fun WorkerFields() {
    val scope = rememberCoroutineScope()
    val set = Downloads.settings
    // They follow the key made by the guide, and the PC's code.
    var url by rememberSaveable(set.relayUrl) { mutableStateOf(set.relayUrl) }
    var key by remember(set.relayKey) { mutableStateOf(set.relayKey) }
    var checking by remember { mutableStateOf(false) }
    var check by remember { mutableStateOf<RelayCheck?>(null) }
    Field(url, { url = it; check = null }, R.string.relay_address)
    Spacer(Modifier.height(8.dp))
    Field(key, { key = it; check = null }, R.string.relay_key, secret = true)
    MainButton(
        stringResource(if (checking) R.string.relay_checking else R.string.relay_check),
        Modifier.fillMaxWidth().padding(top = 14.dp),
        enabled = !checking,
    ) {
        checking = true
        scope.launch {
            val address = url.trim().let { if (it.isEmpty() || "://" in it) it else "https://$it" }
            val c = withContext(Dispatchers.IO) { Downloads.check(address, key) }
            checking = false
            val now = Downloads.settings
            // One that works is what the user wants to use.
            Downloads.save(now.copy(relayOn = now.relayOn || c.state == "ok", relayUrl = address, relayKey = key.trim()))
            url = address
            check = c
        }
    }
    check?.let {
        val color = if (it.state == "ok") MaterialTheme.colorScheme.tertiary else MaterialTheme.colorScheme.error
        Row(Modifier.padding(top = 12.dp), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
            Dot(color)
            Text(verdict(it), color = color, fontSize = 14.sp)
        }
    }
}

/** How to get a Worker, step by step, with what has to be copied. */
@Composable
fun WorkerGuide() {
    val c = LocalContext.current
    Column(verticalArrangement = Arrangement.spacedBy(16.dp)) {
        Step(1, R.string.guide_1, R.string.guide_1_button, R.drawable.ic_external) {
            browse(c, "https://dash.cloudflare.com/?to=/:account/workers-and-pages/create")
        }
        Step(2, R.string.guide_2)
        Step(3, R.string.guide_3, R.string.guide_3_button, R.drawable.ic_copy) { copy(c, Downloads.worker()) }
        Step(4, R.string.guide_4, R.string.guide_4_button, R.drawable.ic_key) {
            val set = Downloads.settings
            val key = set.relayKey.ifBlank { newKey() }
            Downloads.save(set.copy(relayKey = key))
            copy(c, key, secret = true)
        }
        Step(5, R.string.guide_5)
    }
}

private fun newKey(): String {
    val letters = ('a'..'z') + ('A'..'Z') + ('0'..'9')
    val random = SecureRandom()
    return String(CharArray(32) { letters[random.nextInt(letters.size)] })
}

@Composable
fun Step(n: Int, text: Int, button: Int? = null, icon: Int? = null, onClick: () -> Unit = {}) =
    Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        Box(Modifier.size(26.dp).clip(CircleShape).background(MaterialTheme.colorScheme.secondaryContainer), Alignment.Center) {
            Text("$n", color = MaterialTheme.colorScheme.primary, fontSize = 13.sp, fontWeight = FontWeight.SemiBold, textAlign = TextAlign.Center)
        }
        Column(Modifier.weight(1f)) {
            Text(stringResource(text), Modifier.padding(top = 3.dp), fontSize = 14.sp)
            if (button != null) {
                MainButton(stringResource(button), Modifier.padding(top = 8.dp).height(42.dp), icon, quiet = true, onClick = onClick)
            }
        }
    }

/** Opens a page in the phone's own browser. */
fun browse(c: Context, url: String) {
    runCatching { c.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url)).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }
        .onFailure { Toast.makeText(c, R.string.no_app, Toast.LENGTH_LONG).show() }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun AddRegion(checks: Map<String, RelayCheck>, onClose: () -> Unit) {
    val c = LocalContext.current
    val set = Downloads.settings
    var chosen by remember { mutableStateOf<Region?>(null) }
    ModalBottomSheet(onClose, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true), containerColor = card) {
        Column(
            Modifier.verticalScroll(rememberScrollState()).padding(horizontal = 18.dp).padding(bottom = 18.dp).imePadding(),
            Arrangement.spacedBy(10.dp),
        ) {
            val r = chosen
            if (r == null) {
                Text(stringResource(R.string.add_region), fontSize = 20.sp, fontWeight = FontWeight.SemiBold)
                Hint(stringResource(R.string.add_region_text))
                for (region in Regions.all) {
                    if (region.id in set.regions || checks[region.id]?.state == "ok") continue
                    RegionRow(region.flag, region.name, null, false) { chosen = region }
                }
            } else {
                var url by remember { mutableStateOf(Regions.address(set, r.id).orEmpty()) }
                Text("${r.flag}  ${r.name}", fontSize = 20.sp, fontWeight = FontWeight.SemiBold)
                Hint(stringResource(R.string.region_make))
                val command = "npx wrangler deploy -e ${r.id}\nnpx wrangler secret put KEY -e ${r.id}"
                Text(command, Modifier.fillMaxWidth().clip(RoundedCornerShape(12.dp)).background(card2).padding(12.dp), fontSize = 13.sp)
                Row {
                    TextButton({ copy(c, command) }) { Text(stringResource(R.string.copy)) }
                    TextButton({ browse(c, "$REPOSITORY/blob/main/relay/README.md#regions") }) { Text(stringResource(R.string.guide)) }
                }
                Field(url, { url = it }, R.string.region_address)
                MainButton(stringResource(R.string.use_region), Modifier.fillMaxWidth(), enabled = url.startsWith("https://")) {
                    Downloads.save(set.copy(regions = set.regions + (r.id to url.trim()), region = r.id))
                    onClose()
                }
            }
        }
    }
}
