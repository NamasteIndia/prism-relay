package io.github.namasteindia.prismrelay

import android.graphics.Region
import android.view.ViewGroup
import android.widget.FrameLayout
import androidx.activity.compose.BackHandler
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
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.IconButton
import androidx.compose.material3.LocalTextStyle
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.viewinterop.AndroidView
import androidx.compose.ui.window.Popup
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.mozilla.geckoview.GeckoSession.PermissionDelegate
import org.mozilla.geckoview.GeckoSession.PermissionDelegate.ContentPermission

@Composable
fun BrowserScreen(browser: Browser, padding: PaddingValues, act: Actions, onPage: (String) -> Unit) {
    val onShield = { onPage("browser") }
    val tab = browser.current
    var showTabs by remember { mutableStateOf(false) }
    var showMedia by remember { mutableStateOf(false) }
    // Looking for words in the page; null while that is closed.
    var words by remember(tab) { mutableStateOf<String?>(null) }
    BackHandler(tab != null) { if (tab != null) browser.back(tab) }
    BackHandler(words != null) {
        words = null
        browser.look("")
    }
    Column(Modifier.fillMaxSize().padding(padding).consumeWindowInsets(padding).imePadding()) {
        if (!browser.full) {
            val looking = words
            if (looking != null) FindBar(browser, looking, { words = it; browser.look(it) }) { words = null; browser.look("") }
            else TopBar(browser, tab, onPage, { showTabs = true }, { words = "" }, act)
        }
        if (browser.full) Unit
        else if (tab != null && tab.progress < 100) Bar(tab.progress / 100f, height = 3.dp) else Spacer(Modifier.height(3.dp))
        if (tab == null) {
            StartPage(browser, onShield)
        } else {
            Box(Modifier.weight(1f)) {
                // One view for all tabs: a session can be shown by only one at a time.
                // GeckoView learns where it is on the screen when Android asks for its transparent parts, which Compose never does.
                // Without that TalkBack, lists and the menu for selected text would be a toolbar's height too high.
                val placed = Modifier.fillMaxSize().onGloballyPositioned { browser.host?.view?.gatherTransparentRegion(Region()) }
                AndroidView({ FrameLayout(it) }, placed, onRelease = { it.removeAllViews() }) { frame ->
                    val view = browser.host?.view ?: return@AndroidView
                    if (view.parent !== frame) {
                        (view.parent as? ViewGroup)?.removeView(view)
                        frame.addView(view, FrameLayout.LayoutParams(-1, -1))
                    }
                    if (view.session !== tab.session) {
                        view.releaseSession()
                        view.setSession(tab.session)
                    }
                }
                if (tab.media.isNotEmpty() && !browser.full) {
                    MainButton(
                        stringResource(R.string.media_found, tab.media.size),
                        Modifier.align(Alignment.BottomEnd).padding(16.dp), R.drawable.ic_download,
                    ) { showMedia = true }
                }
            }
        }
    }
    if (tab != null && browser.shield.failed) {
        AlertDialog(
            { browser.back(tab) },
            { TextButton({ browser.shield.again() }) { Text(stringResource(R.string.retry)) } },
            dismissButton = { TextButton({ browser.back(tab) }) { Text(stringResource(R.string.cancel)) } },
            title = { Text(stringResource(R.string.shield_failed), fontSize = 18.sp) },
            text = { Text(stringResource(R.string.shield_failed_text)) },
            containerColor = card,
        )
    }
    if (showTabs) TabSheet(browser) { showTabs = false }
    if (showMedia && tab != null) MediaSheet(browser, tab) { showMedia = false }
    browser.held?.let { HeldSheet(browser, it) }
    if (tab != null) AddonPopup(browser)
    browser.outside?.let { intent ->
        val c = LocalContext.current
        AlertDialog(
            { browser.outside = null },
            {
                TextButton({
                    browser.outside = null
                    runCatching { c.startActivity(intent) }
                }) { Text(stringResource(R.string.open)) }
            },
            dismissButton = { TextButton({ browser.outside = null }) { Text(stringResource(R.string.cancel)) } },
            title = { Text(stringResource(R.string.leave_title), fontSize = 18.sp) },
            text = { Text(stringResource(R.string.leave_text, intent.data.toString().take(120))) },
            containerColor = card,
        )
    }
}

@Composable
private fun FindBar(browser: Browser, words: String, onWords: (String) -> Unit, onClose: () -> Unit) = Row(
    Modifier.fillMaxWidth().height(60.dp).padding(start = 12.dp, end = 4.dp), verticalAlignment = Alignment.CenterVertically,
) {
    val focus = remember { FocusRequester() }
    LaunchedEffect(Unit) { focus.requestFocus() }
    val name = stringResource(R.string.find_in_page)
    Box(Modifier.weight(1f).height(44.dp).clip(CircleShape).background(card2).padding(horizontal = 16.dp), Alignment.CenterStart) {
        if (words.isEmpty()) Text(name, color = muted, fontSize = 14.sp)
        BasicTextField(
            words, onWords, Modifier.fillMaxWidth().focusRequester(focus).semantics { contentDescription = name },
            textStyle = LocalTextStyle.current.copy(color = MaterialTheme.colorScheme.onSurface, fontSize = 14.sp),
            cursorBrush = SolidColor(MaterialTheme.colorScheme.primary), singleLine = true,
            keyboardOptions = KeyboardOptions(autoCorrectEnabled = false, imeAction = ImeAction.Search),
            keyboardActions = KeyboardActions(onSearch = { browser.look(words) }),
        )
    }
    browser.found?.let { (at, all) -> Text("$at/$all", Modifier.padding(start = 10.dp), muted, fontSize = 13.sp) }
    IconButton({ browser.look(words, back = true) }, Modifier.size(40.dp)) { Glyph(R.drawable.ic_arrow_left, stringResource(R.string.previous), 20.dp) }
    IconButton({ browser.look(words) }, Modifier.size(40.dp)) { Glyph(R.drawable.ic_arrow_right, stringResource(R.string.next), 20.dp) }
    IconButton(onClose, Modifier.size(40.dp)) { Glyph(R.drawable.ic_close, stringResource(R.string.close), 20.dp) }
}

@Composable
private fun TopBar(browser: Browser, tab: Tab?, onPage: (String) -> Unit, onTabs: () -> Unit, onFind: () -> Unit, act: Actions) {
    val onShield = { onPage("browser") }
    val focus = LocalFocusManager.current
    // While typing; null shows where the page is.
    var typed by remember(tab) { mutableStateOf<TextFieldValue?>(null) }
    val entered = typed?.takeIf { it.selection.collapsed }?.text.orEmpty()
    val near by produceState(emptyList<Visited>(), entered) {
        value = if (entered.length < 2) emptyList() else withContext(Dispatchers.IO) {
            val marked = Prefs.bookmarks.filter { it.title.contains(entered, true) || it.url.contains(entered, true) }.map { Visited(it.url, it.title, 0) }
            (marked + browser.history.find(entered, 6)).distinctBy { it.url }.take(6)
        }
    }
    if (near.isNotEmpty()) {
        Popup(offset = IntOffset(0, with(LocalDensity.current) { 60.dp.roundToPx() })) {
            Column(Modifier.fillMaxWidth().padding(horizontal = 12.dp).clip(RoundedCornerShape(18.dp)).background(card2).padding(vertical = 6.dp)) {
                for (v in near) {
                    Column(Modifier.fillMaxWidth().clickable { focus.clearFocus(); browser.open(v.url) }.padding(horizontal = 16.dp, vertical = 7.dp)) {
                        Text(v.title, fontWeight = FontWeight.Medium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        Hint(hostOf(v.url))
                    }
                }
            }
        }
    }
    Row(Modifier.fillMaxWidth().height(60.dp).padding(start = 12.dp, end = 4.dp), verticalAlignment = Alignment.CenterVertically) {
        Row(
            Modifier.weight(1f).height(44.dp).clip(CircleShape).background(if (browser.private) MaterialTheme.colorScheme.secondaryContainer else card2).padding(start = 4.dp, end = 14.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            val shieldName = stringResource(R.string.shield_blocked, tab?.blocked ?: 0)
            Row(
                Modifier.height(36.dp).clip(CircleShape).clickable(onClick = onShield).padding(horizontal = 9.dp).semantics { contentDescription = shieldName },
                Arrangement.spacedBy(4.dp), Alignment.CenterVertically,
            ) {
                val on = (Prefs.blockAds || Prefs.blockTrackers) && hostOf(tab?.url.orEmpty()) !in Prefs.unshielded
                Glyph(R.drawable.ic_shield, size = 20.dp, tint = if (on) MaterialTheme.colorScheme.tertiary else MaterialTheme.colorScheme.outline)
                if (tab != null && tab.blocked > 0) Text("${tab.blocked}", fontSize = 12.sp, fontWeight = FontWeight.SemiBold)
            }
            Box(Modifier.weight(1f), Alignment.CenterStart) {
                if (typed == null && tab == null) Text(stringResource(if (browser.private) R.string.search_private else R.string.search_or_address), color = muted, fontSize = 14.sp, maxLines = 1)
                BasicTextField(
                    typed ?: TextFieldValue(tab?.let { hostOf(it.url).ifEmpty { it.url } }.orEmpty()),
                    { if (typed != null) typed = it },
                    Modifier.fillMaxWidth().semantics { contentDescription = "address" }.onFocusChanged {
                        val url = tab?.url.orEmpty()
                        typed = if (it.isFocused) TextFieldValue(url, TextRange(0, url.length)) else null
                    },
                    textStyle = LocalTextStyle.current.copy(color = MaterialTheme.colorScheme.onSurface, fontSize = 14.sp),
                    cursorBrush = SolidColor(MaterialTheme.colorScheme.primary),
                    singleLine = true,
                    keyboardOptions = KeyboardOptions(autoCorrectEnabled = false, keyboardType = KeyboardType.Uri, imeAction = ImeAction.Go),
                    keyboardActions = KeyboardActions(onGo = {
                        val text = typed?.text.orEmpty()
                        focus.clearFocus()
                        browser.go(text)
                    }),
                )
            }
        }
        val tabsName = stringResource(R.string.tabs)
        Box(Modifier.size(44.dp).clip(CircleShape).clickable(onClick = onTabs).semantics { contentDescription = tabsName }, Alignment.Center) {
            Box(Modifier.size(22.dp).border(1.75.dp, MaterialTheme.colorScheme.onSurface, RoundedCornerShape(6.dp)), Alignment.Center) {
                Text("${browser.tabs.size}", fontSize = 11.sp, lineHeight = 13.sp, fontWeight = FontWeight.SemiBold)
            }
        }
        BrowserMenu(browser, tab, onPage, onFind, act)
    }
}

@Composable
private fun BrowserMenu(browser: Browser, tab: Tab?, onPage: (String) -> Unit, onFind: () -> Unit, act: Actions) {
    var open by remember { mutableStateOf(false) }
    val c = LocalContext.current
    Box {
        IconButton({ open = true }) { Glyph(R.drawable.ic_more_vertical, stringResource(R.string.more)) }
        DropdownMenu(open, { open = false }, containerColor = card2) {
            if (tab != null) {
                val marked = Prefs.bookmarks.any { it.url == tab.url }
                Row(Modifier.padding(horizontal = 4.dp)) {
                    IconButton({ open = false; tab.session.goForward() }, enabled = tab.canForward) { Glyph(R.drawable.ic_arrow_right, stringResource(R.string.forward)) }
                    IconButton({ open = false; tab.session.reload() }) { Glyph(R.drawable.ic_refresh_url, stringResource(R.string.reload)) }
                    IconButton({
                        open = false
                        Prefs.bookmarks = if (marked) Prefs.bookmarks.filter { it.url != tab.url }
                        else Prefs.bookmarks + Bookmark(tab.title.ifEmpty { hostOf(tab.url) }, tab.url)
                    }) { Glyph(R.drawable.ic_star, stringResource(R.string.bookmark), tint = if (marked) MaterialTheme.colorScheme.primary else null) }
                }
            }
            Entry(R.string.new_tab) { open = false; browser.show(null); browser.private = false }
            Entry(R.string.new_private_tab) { open = false; browser.show(null); browser.private = true }
            if (tab != null) {
                Entry(R.string.find_in_page) { open = false; onFind() }
                Entry(R.string.copy_link) { open = false; copy(c, tab.url) }
                Entry(R.string.download_page) { open = false; act.offer(NewLink(tab.url)) }
            }
            Entry(if (browser.desktop) R.string.mobile_site else R.string.desktop_site) { open = false; browser.useDesktop(!browser.desktop) }
            Entry(R.string.history) { open = false; onPage("history") }
            Entry(R.string.addons) { open = false; onPage("addons") }
            if (tab != null) AddonButtons(browser) { open = false }
            Entry(R.string.private_browser) { open = false; onPage("browser") }
            Entry(R.string.clear_data, danger = true) { open = false; browser.clear() }
        }
    }
}

@Composable
private fun StartPage(browser: Browser, onShield: () -> Unit) = Column(
    Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(16.dp),
    Arrangement.spacedBy(12.dp),
) {
    Panel(Modifier.clickable(onClick = onShield), MaterialTheme.colorScheme.secondaryContainer) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(14.dp)) {
            Box(Modifier.size(52.dp).clip(CircleShape).background(MaterialTheme.colorScheme.primaryContainer), Alignment.Center) {
                Glyph(R.drawable.ic_shield, size = 26.dp, tint = MaterialTheme.colorScheme.onPrimaryContainer)
            }
            Column {
                Text(stringResource(R.string.blocked_total, Prefs.blocked), fontSize = 18.sp, fontWeight = FontWeight.SemiBold)
                Hint(stringResource(R.string.start_text))
            }
        }
    }
    if (browser.private) Hint(stringResource(R.string.private_text))
    Heading(R.string.bookmarks)
    if (Prefs.bookmarks.isEmpty()) Hint(stringResource(R.string.no_bookmarks))
    for (b in Prefs.bookmarks) {
        Row(
            Modifier.fillMaxWidth().clip(RoundedCornerShape(14.dp)).clickable { browser.open(b.url) }.padding(vertical = 6.dp),
            Arrangement.spacedBy(12.dp), Alignment.CenterVertically,
        ) {
            Box(Modifier.size(42.dp).clip(RoundedCornerShape(12.dp)).background(card2), Alignment.Center) {
                Text(hostOf(b.url).take(1).uppercase(), fontWeight = FontWeight.SemiBold)
            }
            Column(Modifier.weight(1f)) {
                Text(b.title, fontWeight = FontWeight.Medium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                Hint(hostOf(b.url))
            }
            IconButton({ Prefs.bookmarks = Prefs.bookmarks - b }) { Glyph(R.drawable.ic_close, stringResource(R.string.remove_bookmark), 18.dp) }
        }
    }
    Hint(stringResource(R.string.pages_direct))
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun Sheet(onClose: () -> Unit, title: Int, content: @Composable () -> Unit) =
    ModalBottomSheet(onClose, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true), containerColor = card) {
        Column(Modifier.verticalScroll(rememberScrollState()).padding(horizontal = 18.dp).padding(bottom = 18.dp), Arrangement.spacedBy(8.dp)) {
            Text(stringResource(title), fontSize = 20.sp, fontWeight = FontWeight.SemiBold)
            content()
        }
    }

@Composable
private fun TabSheet(browser: Browser, onClose: () -> Unit) = Sheet(onClose, R.string.tabs) {
    for (t in browser.tabs) {
        Row(
            Modifier.fillMaxWidth().clip(RoundedCornerShape(14.dp))
                .background(if (t === browser.current) MaterialTheme.colorScheme.secondaryContainer else card2)
                .clickable { browser.show(t); onClose() }.padding(start = 14.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Column(Modifier.weight(1f).padding(vertical = 8.dp)) {
                Text(t.title.ifEmpty { hostOf(t.url) }, fontWeight = FontWeight.Medium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                Hint(if (t.private) stringResource(R.string.private_tab, hostOf(t.url)) else hostOf(t.url))
            }
            IconButton({ browser.close(t) }) { Glyph(R.drawable.ic_close, stringResource(R.string.close_tab), 18.dp) }
        }
    }
    MainButton(stringResource(R.string.new_tab), Modifier.fillMaxWidth(), R.drawable.ic_plus) { browser.show(null); browser.private = false; onClose() }
    MainButton(stringResource(R.string.new_private_tab), Modifier.fillMaxWidth(), R.drawable.ic_lock, quiet = true) { browser.show(null); browser.private = true; onClose() }
    if (browser.tabs.isNotEmpty()) {
        MainButton(stringResource(R.string.close_all), Modifier.fillMaxWidth(), quiet = true) { browser.closeAll(); onClose() }
    }
}

@Composable
private fun MediaSheet(browser: Browser, tab: Tab, onClose: () -> Unit) = Sheet(onClose, R.string.media_title) {
    for (url in tab.media) {
        val name = url.substringBefore('?').substringAfterLast('/')
        Row(
            Modifier.fillMaxWidth().clip(RoundedCornerShape(14.dp)).clickable { onClose(); browser.download(url, tab, name) }.padding(vertical = 8.dp),
            Arrangement.spacedBy(12.dp), Alignment.CenterVertically,
        ) {
            FileTile(name)
            Column(Modifier.weight(1f)) {
                Text(name, fontWeight = FontWeight.Medium, maxLines = 1, overflow = TextOverflow.MiddleEllipsis)
                val stream = name.endsWith(".m3u8") || name.endsWith(".mpd")
                Hint(if (stream) stringResource(R.string.stream_from, hostOf(url)) else hostOf(url))
            }
            Glyph(R.drawable.ic_download, size = 20.dp, tint = MaterialTheme.colorScheme.primary)
        }
    }
    Hint(stringResource(R.string.media_hint))
}

@Composable
private fun HeldSheet(browser: Browser, held: Browser.Held) {
    val c = LocalContext.current
    val close = { browser.held = null }
    Sheet(close, if (held.link != null) R.string.link else if (held.image != null) R.string.image else R.string.media_one) {
        Hint((held.link ?: held.image ?: held.media).orEmpty().take(300))
        held.link?.let { link ->
            MainButton(stringResource(R.string.download_link), Modifier.fillMaxWidth(), R.drawable.ic_download) { close(); browser.download(link, browser.current) }
            MainButton(stringResource(R.string.open_new_tab), Modifier.fillMaxWidth(), quiet = true) { close(); browser.open(link, newTab = true) }
            MainButton(stringResource(R.string.copy_link), Modifier.fillMaxWidth(), quiet = true) { close(); copy(c, link) }
        }
        held.media?.let { media ->
            MainButton(stringResource(R.string.download_media), Modifier.fillMaxWidth(), R.drawable.ic_download, quiet = held.link != null) { close(); browser.download(media, browser.current) }
        }
        held.image?.let { image ->
            MainButton(stringResource(R.string.download_image), Modifier.fillMaxWidth(), quiet = held.link != null) { close(); browser.download(image, browser.current) }
        }
    }
}

/** What the browser blocks: one switch each. Also in the tutorial. */
@Composable
fun ShieldChoices(onChange: () -> Unit = {}) = ListPanel {
    Choice(R.drawable.ic_shield, R.string.block_ads, R.string.block_ads_text, Prefs.blockAds) { Prefs.blockAds = it; onChange() }
    Choice(R.drawable.ic_search, R.string.block_trackers, R.string.block_trackers_text, Prefs.blockTrackers) { Prefs.blockTrackers = it; onChange() }
    Choice(R.drawable.ic_lock, R.string.block_cookies, R.string.block_cookies_text, Prefs.blockCookies) { Prefs.blockCookies = it; onChange() }
    Choice(R.drawable.ic_link, R.string.clean_links, R.string.clean_links_text, Prefs.cleanLinks) { Prefs.cleanLinks = it; onChange() }
    Choice(R.drawable.ic_images, R.string.block_popups, R.string.block_popups_text, Prefs.blockPopups) { Prefs.blockPopups = it; onChange() }
}

/** The permissions a site can have been given here. */
private val PermissionNames = mapOf(
    PermissionDelegate.PERMISSION_GEOLOCATION to R.string.may_location,
    PermissionDelegate.PERMISSION_MEDIA_KEY_SYSTEM_ACCESS to R.string.may_drm,
    PermissionDelegate.PERMISSION_LOCAL_DEVICE_ACCESS to R.string.may_device,
    PermissionDelegate.PERMISSION_LOCAL_NETWORK_ACCESS to R.string.may_network,
)

@Composable
fun ShieldScreen(browser: Browser, onBack: () -> Unit, onPage: (String) -> Unit) = Page(stringResource(R.string.private_browser), onBack) {
    val tab = browser.current
    val host = tab?.url?.let { android.net.Uri.parse(it).host }
    if (host != null) {
        Panel(padding = 0.dp) {
            Line(
                R.drawable.ic_globe, stringResource(R.string.protect_site, host.removePrefix("www.")),
                stringResource(R.string.shield_blocked_page, tab.blocked),
            ) {
                Toggle(host !in Prefs.unshielded) {
                    browser.protect(tab, it)
                }
            }
            val asked = tab.permissions.mapNotNull { p -> PermissionNames[p.permission]?.let { p to it } }.filter { it.first.value != ContentPermission.VALUE_PROMPT }
            for ((p, name) in asked) {
                var on by remember(p) { mutableStateOf(p.value == ContentPermission.VALUE_ALLOW) }
                Line(R.drawable.ic_lock, stringResource(name)) {
                    Toggle(on) {
                        on = it
                        browser.allow(p, if (it) ContentPermission.VALUE_ALLOW else ContentPermission.VALUE_DENY)
                    }
                }
            }
        }
    }
    ShieldChoices(browser::applyShield)
    ListPanel {
        Line(R.drawable.ic_history, stringResource(R.string.history), stringResource(if (Prefs.keepHistory) R.string.history_on else R.string.history_off), { onPage("history") })
        Line(R.drawable.ic_lock, stringResource(R.string.logins), stringResource(R.string.logins_text), { onPage("logins") })
        Line(R.drawable.ic_programs, stringResource(R.string.addons), stringResource(R.string.addons_short), { onPage("addons") })
        Choice(R.drawable.ic_trash, R.string.forget, R.string.forget_text, Prefs.forget) { Prefs.forget = it }
    }
    MainButton(stringResource(R.string.clear_data), Modifier.fillMaxWidth(), R.drawable.ic_trash, quiet = true) { browser.clear() }
    Hint(stringResource(if (browser.listsReady) R.string.lists_ready else R.string.lists_loading))
    Hint(stringResource(R.string.pages_direct))
}
