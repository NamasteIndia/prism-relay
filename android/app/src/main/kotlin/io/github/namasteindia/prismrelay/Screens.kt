package io.github.namasteindia.prismrelay

import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExtendedFloatingActionButton
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.NavigationBarItemDefaults
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/** What the screens can have done; the activity does it. */
interface Actions {
    /** Opens the New download sheet with this link, or closes it. */
    fun offer(link: NewLink?)

    /** False when it isn't a link. */
    fun add(link: NewLink, relay: Boolean, connections: Int, wifiOnly: Boolean): Boolean
    fun toggle(item: Item)
    fun remove(item: Item, file: Boolean)
    fun open(item: Item)
    fun share(item: Item)
    fun limit(item: Item, bytes: Long)
    fun askNotifications()
}

private val Tabs = listOf(
    R.drawable.ic_download to R.string.tab_downloads,
    R.drawable.ic_browser to R.string.tab_browser,
    R.drawable.ic_proxy to R.string.tab_relay,
    R.drawable.ic_settings to R.string.tab_settings,
)
const val DOWNLOADS = 0
const val BROWSER = 1
const val RELAY = 2

@Composable
fun AppScreen(state: State, speeds: Map<String, List<Long>>, adding: NewLink?, browser: Browser, tab: Int, onTab: (Int) -> Unit, act: Actions) {
    // A page above the tabs: a download's id, or one of the settings' pages.
    var page by rememberSaveable { mutableStateOf<String?>(null) }
    if (!Prefs.tutorialSeen && adding == null) {
        Tutorial(act) { Prefs.tutorialSeen = true }
        return
    }
    BackHandler(page != null) { page = null }
    AnimatedContent(page, label = "page") { now ->
        val item = state.items.find { it.id == now }
        when {
            now == "rules" -> RulesScreen { page = null }
            now == "browser" -> ShieldScreen(browser) { page = null }
            now == "about" -> AboutScreen { page = null }
            item != null -> DetailsScreen(item, speeds[item.id].orEmpty(), { page = null }, act)
            else -> Scaffold(
                bottomBar = { Tabs(tab, onTab) },
                floatingActionButton = {
                    if (tab == DOWNLOADS) {
                        ExtendedFloatingActionButton(
                            text = { Text(stringResource(R.string.add_link), fontSize = 15.sp, fontWeight = FontWeight.SemiBold) },
                            icon = { Glyph(R.drawable.ic_plus, stringResource(R.string.add_link)) },
                            onClick = { act.offer(NewLink("")) },
                            containerColor = MaterialTheme.colorScheme.primaryContainer,
                            contentColor = MaterialTheme.colorScheme.onPrimaryContainer,
                            shape = RoundedCornerShape(18.dp),
                        )
                    }
                },
            ) { padding ->
                when (tab) {
                    DOWNLOADS -> DownloadList(state.items, padding, act) { page = it.id }
                    BROWSER -> BrowserScreen(browser, padding, act) { page = "browser" }
                    RELAY -> RelayScreen(state, padding)
                    else -> SettingsScreen(padding) { page = it }
                }
            }
        }
    }
    if (adding != null) AddSheet(adding, act) { onTab(DOWNLOADS); page = null }
}

@Composable
private fun Tabs(tab: Int, onTab: (Int) -> Unit) = NavigationBar(containerColor = card, tonalElevation = 0.dp) {
    Tabs.forEachIndexed { n, (icon, name) ->
        NavigationBarItem(
            tab == n, { onTab(n) }, { Glyph(icon) },
            label = { Text(stringResource(name), fontSize = 11.5.sp, fontWeight = if (tab == n) FontWeight.SemiBold else FontWeight.Medium) },
            colors = NavigationBarItemDefaults.colors(
                selectedIconColor = MaterialTheme.colorScheme.primary, selectedTextColor = MaterialTheme.colorScheme.onSurface,
                indicatorColor = MaterialTheme.colorScheme.secondaryContainer,
                unselectedIconColor = muted, unselectedTextColor = muted,
            ),
        )
    }
}

private val Filters = listOf(R.string.filter_all, R.string.filter_active, R.string.filter_waiting, R.string.filter_finished)

@Composable
private fun DownloadList(items: List<Item>, padding: PaddingValues, act: Actions, onShow: (Item) -> Unit) {
    var filter by rememberSaveable { mutableIntStateOf(0) }
    var search by rememberSaveable { mutableStateOf<String?>(null) }
    BackHandler(search != null) { search = null }
    val shown = items.filter {
        when (filter) {
            1 -> it.status == "running"
            2 -> it.status == "waiting" || it.status == "paused" || it.status == "failed"
            3 -> it.status == "done"
            else -> true
        } && it.name.contains(search.orEmpty(), ignoreCase = true)
    }
    LazyColumn(
        Modifier.fillMaxSize().padding(padding),
        contentPadding = PaddingValues(start = 16.dp, end = 16.dp, bottom = 96.dp),
    ) {
        item {
            Title(R.string.tab_downloads, logo = true) {
                IconButton({ search = if (search == null) "" else null }) { Glyph(R.drawable.ic_search, stringResource(R.string.search)) }
                ListMenu(items, act)
            }
        }
        if (search != null) {
            item { Field(search.orEmpty(), { search = it }, R.string.search) }
        }
        item {
            Row(Modifier.padding(bottom = 8.dp).horizontalScroll(rememberScrollState()), Arrangement.spacedBy(8.dp)) {
                Filters.forEachIndexed { n, name -> Chip(stringResource(name), filter == n) { filter = n } }
            }
        }
        if (shown.isEmpty()) {
            item {
                Column(Modifier.fillMaxWidth().padding(top = 96.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                    Box(Modifier.size(76.dp).clip(CircleShape).background(MaterialTheme.colorScheme.secondaryContainer), Alignment.Center) {
                        Glyph(R.drawable.ic_download, size = 32.dp, tint = MaterialTheme.colorScheme.primary)
                    }
                    Text(
                        stringResource(if (items.isEmpty()) R.string.empty_title else R.string.nothing_here),
                        Modifier.padding(top = 18.dp, bottom = 6.dp), fontSize = 18.sp, fontWeight = FontWeight.SemiBold,
                    )
                    if (items.isEmpty()) {
                        Text(stringResource(R.string.empty_text), Modifier.width(270.dp), color = muted, textAlign = TextAlign.Center)
                    }
                }
            }
        }
        items(shown, key = { it.id }) { item ->
            Row(
                Modifier.fillMaxWidth().clip(RoundedCornerShape(14.dp)).clickable { onShow(item) }.padding(vertical = 11.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                FileTile(item.name)
                Column(Modifier.weight(1f)) {
                    Text(item.name, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.MiddleEllipsis)
                    if (item.status == "running" || item.status == "paused") Bar(item.fraction, Modifier.padding(top = 8.dp))
                    Text(
                        statusText(LocalContext.current, item),
                        Modifier.padding(top = 3.dp),
                        color = if (item.status == "failed") MaterialTheme.colorScheme.error else muted,
                        fontSize = 12.5.sp,
                        lineHeight = 17.sp,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                val (icon, name) = mainAction(item)
                Box(Modifier.size(40.dp).clip(CircleShape).background(card2).clickable { act.toggle(item) }, Alignment.Center) {
                    Glyph(icon, stringResource(name), 18.dp)
                }
            }
        }
    }
}

@Composable
private fun ListMenu(items: List<Item>, act: Actions) {
    var open by remember { mutableStateOf(false) }
    Box {
        IconButton({ open = true }) { Glyph(R.drawable.ic_more_vertical, stringResource(R.string.more)) }
        DropdownMenu(open, { open = false }, containerColor = card2) {
            Entry(R.string.pause_all_downloads) { open = false; items.filter { it.active }.forEach(act::toggle) }
            Entry(R.string.resume_all) { open = false; items.filter { it.status == "paused" || it.status == "failed" }.forEach(act::toggle) }
            Entry(R.string.clear_finished) { open = false; items.filter { it.status == "done" }.forEach { act.remove(it, false) } }
        }
    }
}

@Composable
fun Entry(name: Int, danger: Boolean = false, onClick: () -> Unit) = DropdownMenuItem(
    { Text(stringResource(name), color = if (danger) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurface) },
    onClick,
)

/** The button that fits where a download stands. */
fun mainAction(i: Item) = when (i.status) {
    "done" -> R.drawable.ic_open_file to R.string.open
    "paused" -> R.drawable.ic_resume to R.string.resume
    "failed" -> R.drawable.ic_retry to R.string.retry
    else -> R.drawable.ic_pause to R.string.pause
}

/** How many connections a download may use; 0 leaves it to the engine. */
val Connections = listOf(0, 1, 2, 4, 8, 16, 32)

@Composable
fun connectionsText(n: Int) = if (n == 0) stringResource(R.string.automatic) else stringResource(R.string.at_once, n)

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun AddSheet(link: NewLink, act: Actions, onAdded: () -> Unit) {
    val set = Downloads.settings
    val relayReady = set.relayOn && set.relayAddress.isNotBlank()
    var wrong by remember { mutableStateOf(false) }
    var relay by rememberSaveable { mutableStateOf(true) }
    var wifi by rememberSaveable { mutableStateOf(false) }
    var connections by rememberSaveable { mutableIntStateOf(0) }
    var choosing by remember { mutableStateOf(false) }
    ModalBottomSheet(
        { act.offer(null) },
        sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true),
        containerColor = card,
    ) {
        Column(
            Modifier.verticalScroll(rememberScrollState()).padding(horizontal = 18.dp).padding(bottom = 18.dp).imePadding(),
            Arrangement.spacedBy(10.dp),
        ) {
            Text(stringResource(R.string.new_download), fontSize = 20.sp, fontWeight = FontWeight.SemiBold)
            if (link.name.isNotEmpty()) {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    FileTile(link.name)
                    Column {
                        Text(link.name, fontWeight = FontWeight.SemiBold, maxLines = 2, overflow = TextOverflow.MiddleEllipsis)
                        val from = hostOf(link.url)
                        Text(
                            link.size?.let { stringResource(R.string.size_from, formatSize(LocalContext.current, it), from) } ?: from,
                            color = muted, fontSize = 12.5.sp,
                        )
                    }
                }
            } else {
                OutlinedTextField(
                    link.url,
                    { wrong = false; act.offer(link.copy(url = it)) },
                    Modifier.fillMaxWidth(),
                    label = { Text(stringResource(R.string.link)) },
                    isError = wrong,
                    supportingText = if (wrong) ({ Text(stringResource(R.string.not_a_link)) }) else null,
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri),
                    maxLines = 3,
                    shape = RoundedCornerShape(14.dp),
                )
            }
            SheetRow(R.drawable.ic_folder, R.string.save_to, stringResource(R.string.folder)) {}
            SheetRow(
                R.drawable.ic_proxy, R.string.through_relay,
                when {
                    !relayReady -> stringResource(R.string.relay_is_off)
                    !relay -> stringResource(R.string.connects_directly)
                    else -> Regions.find(set.region)?.name ?: stringResource(R.string.near_you)
                },
            ) { if (relayReady) Toggle(relay) { relay = it } }
            SheetRow(R.drawable.ic_bolt, R.string.connections, connectionsText(if (connections == 0) set.connections else connections), { choosing = !choosing }) {
                Glyph(if (choosing) R.drawable.ic_close else R.drawable.ic_chevron_right, size = 18.dp)
            }
            if (choosing) {
                Row(Modifier.horizontalScroll(rememberScrollState()), Arrangement.spacedBy(8.dp)) {
                    for (n in Connections) {
                        Chip(if (n == 0) stringResource(R.string.automatic) else "$n", connections == n) { connections = n; choosing = false }
                    }
                }
            }
            Row(Modifier.fillMaxWidth().clickable { wifi = !wifi }.padding(horizontal = 2.dp), verticalAlignment = Alignment.CenterVertically) {
                Text(stringResource(R.string.only_wifi), Modifier.weight(1f), fontWeight = FontWeight.Medium)
                Toggle(wifi || set.wifiOnly) { wifi = it }
            }
            MainButton(stringResource(R.string.download), Modifier.fillMaxWidth(), R.drawable.ic_download) {
                if (act.add(link, relay, connections, wifi)) onAdded() else wrong = true
            }
        }
    }
}

@Composable
private fun SheetRow(icon: Int, label: Int, value: String, onClick: (() -> Unit)? = null, end: @Composable () -> Unit) = Row(
    Modifier.fillMaxWidth().clip(RoundedCornerShape(14.dp)).background(card2)
        .then(if (onClick != null) Modifier.clickable(onClick = onClick) else Modifier)
        .height(58.dp).padding(horizontal = 14.dp),
    verticalAlignment = Alignment.CenterVertically,
    horizontalArrangement = Arrangement.spacedBy(12.dp),
) {
    Glyph(icon)
    Column(Modifier.weight(1f)) {
        Text(stringResource(label), color = muted, fontSize = 11.5.sp, lineHeight = 15.sp)
        Text(value, fontWeight = FontWeight.Medium, fontSize = 14.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
    end()
}

/** Chooses a speed limit, in MB/s. */
@Composable
fun LimitDialog(now: Long, onClose: () -> Unit, onChoose: (Long) -> Unit) = AlertDialog(
    onClose,
    { TextButton(onClose) { Text(stringResource(R.string.close)) } },
    title = { Text(stringResource(R.string.limit_speed), fontSize = 18.sp) },
    text = {
        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
            for (row in listOf(0, 1, 2, 5, 10, 20).chunked(3)) {
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    for (mb in row) {
                        val name = if (mb == 0) stringResource(R.string.no_limit) else stringResource(R.string.mb_per_second, mb)
                        Chip(name, now == mb * 1_000_000L) { onChoose(mb * 1_000_000L); onClose() }
                    }
                }
            }
        }
    },
    containerColor = card,
)
