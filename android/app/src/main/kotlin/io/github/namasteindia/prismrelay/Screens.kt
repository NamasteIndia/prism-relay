package io.github.namasteindia.prismrelay

import androidx.annotation.DrawableRes
import androidx.annotation.StringRes
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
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
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExtendedFloatingActionButton
import androidx.compose.material3.FilledTonalIconButton
import androidx.compose.material3.Icon
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

@Composable
private fun Glyph(@DrawableRes icon: Int, label: String? = null, modifier: Modifier = Modifier) =
    Icon(painterResource(icon), label, modifier.size(22.dp))

@Composable
fun AppScreen(
    state: State,
    adding: String?,
    onAdding: (String?) -> Unit,
    onAdd: (String) -> Boolean,
    onPause: (Item) -> Unit,
    onResume: (Item) -> Unit,
    onRemove: (Item, Boolean) -> Unit,
    onOpen: (Item) -> Unit,
) {
    var tab by rememberSaveable { mutableIntStateOf(0) }
    var shown by rememberSaveable { mutableStateOf<String?>(null) }
    Scaffold(
        bottomBar = {
            NavigationBar(containerColor = MaterialTheme.colorScheme.surfaceContainer) {
                listOf(R.drawable.ic_download to R.string.tab_downloads, R.drawable.ic_proxy to R.string.tab_relay)
                    .forEachIndexed { n, (icon, name) ->
                        NavigationBarItem(tab == n, { tab = n }, { Glyph(icon) }, label = { Text(stringResource(name)) })
                    }
            }
        },
        floatingActionButton = {
            if (tab == 0) {
                ExtendedFloatingActionButton(
                    text = { Text(stringResource(R.string.add_link), fontWeight = FontWeight.SemiBold) },
                    icon = { Glyph(R.drawable.ic_plus) },
                    onClick = { onAdding("") },
                )
            }
        },
    ) { padding ->
        if (tab == 0) {
            DownloadList(state.items, padding, onPause, onResume, onOpen) { shown = it.id }
        } else {
            RelayScreen(padding)
        }
    }
    if (adding != null) AddSheet(adding, state.relayOn, onAdding) { url -> onAdd(url).also { if (it) tab = 0 } }
    state.items.find { it.id == shown }?.let { item ->
        DetailsSheet(item, { shown = null }, onPause, onResume, onOpen) { file -> shown = null; onRemove(item, file) }
    }
}

@Composable
private fun Title(@StringRes text: Int) = Row(
    Modifier.padding(top = 12.dp, bottom = 14.dp),
    verticalAlignment = Alignment.CenterVertically,
    horizontalArrangement = Arrangement.spacedBy(12.dp),
) {
    Box(Modifier.size(34.dp).clip(RoundedCornerShape(8.dp)).background(Color.White), Alignment.Center) {
        Image(painterResource(R.drawable.ic_launcher_foreground), null, Modifier.size(54.dp))
    }
    Text(stringResource(text), fontSize = 24.sp, fontWeight = FontWeight.SemiBold)
}

@Composable
private fun DownloadList(
    items: List<Item>,
    padding: PaddingValues,
    onPause: (Item) -> Unit,
    onResume: (Item) -> Unit,
    onOpen: (Item) -> Unit,
    onShow: (Item) -> Unit,
) {
    LazyColumn(
        Modifier.fillMaxSize().padding(padding),
        contentPadding = PaddingValues(start = 16.dp, end = 16.dp, bottom = 96.dp),
    ) {
        item { Title(R.string.tab_downloads) }
        if (items.isEmpty()) {
            item {
                Column(Modifier.fillMaxWidth().padding(top = 120.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                    Text(stringResource(R.string.empty_title), fontSize = 18.sp, fontWeight = FontWeight.SemiBold)
                    Spacer(Modifier.height(6.dp))
                    Text(
                        stringResource(R.string.empty_text),
                        Modifier.width(260.dp),
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        textAlign = TextAlign.Center,
                    )
                }
            }
        }
        items(items, key = { it.id }) { item ->
            Row(
                Modifier.fillMaxWidth().clip(RoundedCornerShape(14.dp)).clickable { onShow(item) }.padding(vertical = 11.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                FileTile(item.name)
                Column(Modifier.weight(1f)) {
                    Text(item.name, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.MiddleEllipsis)
                    if (item.status == "running" || item.status == "paused") Progress(item, Modifier.padding(top = 8.dp))
                    Text(
                        statusText(LocalContext.current, item),
                        Modifier.padding(top = 4.dp),
                        color = if (item.status == "failed") MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurfaceVariant,
                        fontSize = 13.sp,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                val action = action(item)
                FilledTonalIconButton({ act(item, onPause, onResume, onOpen) }) {
                    Glyph(action.first, stringResource(action.second))
                }
            }
        }
    }
}

private fun action(i: Item) = when (i.status) {
    "done" -> R.drawable.ic_open_file to R.string.open
    "paused" -> R.drawable.ic_resume to R.string.resume
    "failed" -> R.drawable.ic_retry to R.string.retry
    else -> R.drawable.ic_pause to R.string.pause
}

private fun act(i: Item, onPause: (Item) -> Unit, onResume: (Item) -> Unit, onOpen: (Item) -> Unit) = when (i.status) {
    "done" -> onOpen(i)
    "paused", "failed" -> onResume(i)
    else -> onPause(i)
}

@Composable
private fun Progress(item: Item, modifier: Modifier = Modifier) = LinearProgressIndicator(
    progress = { item.fraction },
    modifier = modifier.fillMaxWidth().height(4.dp),
    trackColor = MaterialTheme.colorScheme.surfaceContainerHighest,
    gapSize = 0.dp,
    drawStopIndicator = {},
)

/** The file type's tile, as in the Windows app. */
@Composable
private fun FileTile(name: String) {
    val (icon, tint) = when (name.substringAfterLast('.', "").lowercase()) {
        "mp4", "mkv", "webm", "mov", "avi", "m4v", "ts" -> R.drawable.ic_file_video to Color(0xFF8B7BFF)
        "mp3", "flac", "m4a", "ogg", "opus", "wav", "aac" -> R.drawable.ic_file_audio to Color(0xFFFF7F8F)
        "jpg", "jpeg", "png", "gif", "webp", "svg", "heic", "avif" -> R.drawable.ic_file_image to Color(0xFF2ED3A9)
        "zip", "rar", "7z", "gz", "xz", "zst", "tar", "bz2" -> R.drawable.ic_file_archive to Color(0xFFF2C14E)
        "pdf" -> R.drawable.ic_file_pdf to Color(0xFFFF6B5E)
        "doc", "docx", "txt", "md", "xls", "xlsx", "csv", "ppt", "pptx", "epub" -> R.drawable.ic_file_document to Color(0xFF46A8FF)
        "apk", "apks", "xapk", "aab" -> R.drawable.ic_file_android to Color(0xFF4CC97F)
        "iso", "img", "dmg" -> R.drawable.ic_disk_image to Color(0xFF7F9CC0)
        else -> R.drawable.ic_file to Color(0xFF80859A)
    }
    Box(
        Modifier.size(44.dp).clip(RoundedCornerShape(12.dp))
            .background(Brush.verticalGradient(listOf(lerp(tint, Color.White, .08f), lerp(tint, Color.Black, .4f)))),
        Alignment.Center,
    ) { Icon(painterResource(icon), null, Modifier.size(22.dp), tint = Color.White) }
}

@Composable
private fun MainButton(text: String, modifier: Modifier = Modifier, enabled: Boolean = true, onClick: () -> Unit) = Button(
    onClick,
    modifier.height(50.dp),
    enabled,
    colors = ButtonDefaults.buttonColors(MaterialTheme.colorScheme.primaryContainer, MaterialTheme.colorScheme.onPrimaryContainer),
) { Text(text, fontWeight = FontWeight.SemiBold) }

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun AddSheet(url: String, relayOn: Boolean, onUrl: (String?) -> Unit, onAdd: (String) -> Boolean) {
    var wrong by remember { mutableStateOf(false) }
    ModalBottomSheet({ onUrl(null) }, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
        Column(Modifier.padding(horizontal = 20.dp).padding(bottom = 20.dp).imePadding()) {
            Text(stringResource(R.string.new_download), fontSize = 20.sp, fontWeight = FontWeight.SemiBold)
            OutlinedTextField(
                url,
                { wrong = false; onUrl(it) },
                Modifier.fillMaxWidth().padding(top = 12.dp),
                label = { Text(stringResource(R.string.link)) },
                isError = wrong,
                supportingText = if (wrong) ({ Text(stringResource(R.string.not_a_link)) }) else null,
                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri),
                maxLines = 4,
                shape = RoundedCornerShape(14.dp),
            )
            Spacer(Modifier.height(10.dp))
            Hint(if (relayOn) R.string.through_relay else R.string.relay_is_off)
            Hint(R.string.save_to)
            MainButton(stringResource(R.string.download), Modifier.fillMaxWidth().padding(top = 16.dp)) { wrong = !onAdd(url) }
        }
    }
}

@Composable
private fun Hint(@StringRes text: Int) = Text(
    stringResource(text),
    Modifier.padding(vertical = 2.dp),
    color = MaterialTheme.colorScheme.onSurfaceVariant,
    fontSize = 14.sp,
)

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun DetailsSheet(
    item: Item,
    onClose: () -> Unit,
    onPause: (Item) -> Unit,
    onResume: (Item) -> Unit,
    onOpen: (Item) -> Unit,
    onRemove: (Boolean) -> Unit,
) {
    val c = LocalContext.current
    ModalBottomSheet(onClose, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
        Column(Modifier.padding(horizontal = 20.dp).padding(bottom = 12.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                FileTile(item.name)
                Column {
                    Text(item.name, fontWeight = FontWeight.SemiBold, fontSize = 17.sp)
                    Text(statusText(c, item), color = MaterialTheme.colorScheme.onSurfaceVariant, fontSize = 14.sp)
                }
            }
            if (item.status != "done") Progress(item, Modifier.padding(vertical = 16.dp)) else Spacer(Modifier.height(12.dp))
            if (item.status == "running") {
                Fact(R.string.speed, "${formatSize(c, item.speed)}/s")
                Fact(R.string.time_left, formatTime(item.secondsLeft))
                Fact(R.string.connections, item.connections.toString())
            }
            if (item.status != "waiting") {
                Fact(
                    R.string.route,
                    when {
                        !item.relayed -> stringResource(R.string.route_direct)
                        item.colo != null -> stringResource(R.string.route_relay_colo, item.colo)
                        else -> stringResource(R.string.route_relay)
                    },
                )
            }
            Text(
                item.url,
                Modifier.padding(vertical = 10.dp),
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                fontSize = 13.sp,
                maxLines = 3,
                overflow = TextOverflow.Ellipsis,
            )
            MainButton(stringResource(action(item).second), Modifier.fillMaxWidth()) { act(item, onPause, onResume, onOpen) }
            Row {
                TextButton({ onRemove(false) }) { Text(stringResource(R.string.remove)) }
                if (item.status == "done") {
                    TextButton({ onRemove(true) }) { Text(stringResource(R.string.delete), color = MaterialTheme.colorScheme.error) }
                }
            }
        }
    }
}

@Composable
private fun Fact(@StringRes name: Int, value: String) = Row(Modifier.fillMaxWidth().padding(vertical = 5.dp)) {
    Text(stringResource(name), Modifier.weight(1f), color = MaterialTheme.colorScheme.onSurfaceVariant)
    Text(value, fontWeight = FontWeight.Medium)
}

@Composable
private fun RelayScreen(padding: PaddingValues) {
    val scope = rememberCoroutineScope()
    var saved by remember { mutableStateOf(Downloads.settings()) }
    var url by rememberSaveable { mutableStateOf(saved.url) }
    var key by remember { mutableStateOf(saved.key) }
    var checking by remember { mutableStateOf(false) }
    var check by remember { mutableStateOf<RelayCheck?>(null) }
    fun save(s: RelaySettings) {
        Downloads.save(s)
        saved = s
    }
    Column(
        Modifier.fillMaxSize().padding(padding).imePadding().verticalScroll(rememberScrollState()).padding(horizontal = 16.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Title(R.string.tab_relay)
        Panel { Choice(R.string.relay_on, R.string.relay_on_text, saved.on) { save(saved.copy(on = it)) } }
        Panel {
            OutlinedTextField(
                url, { url = it; check = null }, Modifier.fillMaxWidth(),
                label = { Text(stringResource(R.string.relay_address)) },
                keyboardOptions = KeyboardOptions(autoCorrectEnabled = false, keyboardType = KeyboardType.Uri),
                singleLine = true, shape = RoundedCornerShape(14.dp),
            )
            Spacer(Modifier.height(8.dp))
            OutlinedTextField(
                key, { key = it; check = null }, Modifier.fillMaxWidth(),
                label = { Text(stringResource(R.string.relay_key)) },
                visualTransformation = PasswordVisualTransformation(),
                keyboardOptions = KeyboardOptions(autoCorrectEnabled = false, keyboardType = KeyboardType.Password),
                singleLine = true, shape = RoundedCornerShape(14.dp),
            )
            MainButton(
                stringResource(if (checking) R.string.relay_checking else R.string.relay_check),
                Modifier.fillMaxWidth().padding(top = 14.dp),
                enabled = !checking,
            ) {
                checking = true
                scope.launch {
                    val c = withContext(Dispatchers.IO) { Downloads.check(url, key) }
                    checking = false
                    check = c
                    // One that works is what the user wants to use.
                    save(saved.copy(on = saved.on || c.state == "ok", url = url.trim(), key = key.trim()))
                }
            }
            check?.let { Verdict(it) }
        }
        Panel { Choice(R.string.relay_strict, R.string.relay_strict_text, saved.strict) { save(saved.copy(strict = it)) } }
        Hint(R.string.relay_later)
        Text(
            stringResource(R.string.about, BuildConfig.VERSION_NAME),
            Modifier.padding(bottom = 24.dp),
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            fontSize = 12.sp,
        )
    }
}

@Composable
private fun Panel(content: @Composable () -> Unit) = Card(
    Modifier.fillMaxWidth(),
    shape = RoundedCornerShape(20.dp),
    colors = CardDefaults.cardColors(MaterialTheme.colorScheme.surfaceContainer),
) { Column(Modifier.padding(16.dp)) { content() } }

@Composable
private fun Choice(@StringRes name: Int, @StringRes text: Int, on: Boolean, onChange: (Boolean) -> Unit) = Row(
    Modifier.clickable { onChange(!on) },
    verticalAlignment = Alignment.CenterVertically,
    horizontalArrangement = Arrangement.spacedBy(12.dp),
) {
    Column(Modifier.weight(1f)) {
        Text(stringResource(name), fontWeight = FontWeight.SemiBold)
        Text(stringResource(text), color = MaterialTheme.colorScheme.onSurfaceVariant, fontSize = 13.sp)
    }
    Switch(
        on, onChange,
        colors = SwitchDefaults.colors(checkedTrackColor = MaterialTheme.colorScheme.primaryContainer, checkedThumbColor = Color.White),
    )
}

@Composable
private fun Verdict(c: RelayCheck) = Row(
    Modifier.padding(top = 12.dp),
    verticalAlignment = Alignment.CenterVertically,
    horizontalArrangement = Arrangement.spacedBy(8.dp),
) {
    val good = c.state == "ok"
    val color = if (good) MaterialTheme.colorScheme.tertiary else MaterialTheme.colorScheme.error
    Box(Modifier.size(8.dp).background(color, CircleShape))
    Text(
        when {
            good && c.colo != null -> stringResource(R.string.relay_ok_colo, c.pingMs ?: 0, c.colo)
            good -> stringResource(R.string.relay_ok, c.pingMs ?: 0)
            c.state == "key" -> stringResource(R.string.relay_wrong_key)
            c.state == "address" -> stringResource(R.string.relay_bad_address)
            c.state == "error" -> stringResource(R.string.relay_error, c.error ?: "")
            else -> stringResource(R.string.relay_unreachable)
        },
        color = color,
        fontSize = 14.sp,
    )
}
