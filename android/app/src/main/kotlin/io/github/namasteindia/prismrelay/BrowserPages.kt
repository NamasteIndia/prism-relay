package io.github.namasteindia.prismrelay

import android.text.format.DateUtils
import android.widget.FrameLayout
import androidx.compose.foundation.Image
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Checkbox
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.mozilla.geckoview.GeckoView

/** The pages of the browser beside the web itself: history, saved sign-ins, add-ons. */
@Composable
private fun <T> Browse(title: Int, all: List<T>, empty: Int, onBack: () -> Unit, menu: @Composable () -> Unit, top: @Composable () -> Unit = {}, row: @Composable (T) -> Unit) =
    Surface(Modifier.fillMaxSize()) {
        LazyColumn(Modifier.padding(horizontal = 16.dp), contentPadding = systemBars()) {
            item { BackTitle(stringResource(title), onBack) { menu() } }
            item { top() }
            if (all.isEmpty()) item { Hint(stringResource(empty), Modifier.padding(vertical = 12.dp)) }
            items(all) { row(it) }
        }
    }

@Composable
fun HistoryScreen(browser: Browser, onBack: () -> Unit, onOpen: (String) -> Unit) {
    var words by remember { mutableStateOf("") }
    var list by remember { mutableStateOf<List<Visited>>(emptyList()) }
    var change by remember { mutableStateOf(0) }
    LaunchedEffect(words, change) { list = withContext(Dispatchers.IO) { browser.history.find(words, 300) } }
    Browse(R.string.history, list, if (Prefs.keepHistory) R.string.history_empty else R.string.history_off, onBack, {
        TextButton({ browser.clearHistory { change++ } }) { Text(stringResource(R.string.clear)) }
    }, {
        Column {
            Field(words, { words = it }, R.string.search)
            ListPanel { Choice(R.drawable.ic_history, R.string.keep_history, R.string.keep_history_text, Prefs.keepHistory) { Prefs.keepHistory = it } }
        }
    }) { v ->
        Row(
            Modifier.fillMaxWidth().clip(RoundedCornerShape(14.dp)).clickable { onOpen(v.url) }.padding(vertical = 6.dp, horizontal = 2.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Column(Modifier.weight(1f)) {
                Text(v.title, fontWeight = FontWeight.Medium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                Hint("${hostOf(v.url)}, ${DateUtils.getRelativeTimeSpanString(v.at)}")
            }
            IconButton({ browser.history.remove(v.url); change++ }) { Glyph(R.drawable.ic_close, stringResource(R.string.remove_page), 18.dp) }
        }
    }
}

@Composable
fun LoginsScreen(browser: Browser, onBack: () -> Unit) {
    var list by remember { mutableStateOf(browser.logins.all()) }
    Browse(R.string.logins, list, R.string.logins_empty, onBack, {}, {
        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
            ListPanel { Choice(R.drawable.ic_lock, R.string.save_logins, R.string.save_logins_text, Prefs.saveLogins) { Prefs.saveLogins = it } }
        }
    }) { l ->
        Row(Modifier.fillMaxWidth().padding(vertical = 6.dp, horizontal = 2.dp), verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f)) {
                Text(hostOf(l.origin), fontWeight = FontWeight.Medium)
                Hint(l.username.ifEmpty { stringResource(R.string.no_user_name) })
            }
            IconButton({
                browser.logins.remove(l)
                list = browser.logins.all()
            }) { Glyph(R.drawable.ic_trash, stringResource(R.string.remove_login), 18.dp) }
        }
    }
}

@Composable
fun AddonsScreen(browser: Browser, onBack: () -> Unit, onOpen: (String) -> Unit) {
    val addons = browser.addons
    val own = addons.list
    val offers = Offers.filter { o -> own.none { it.metaData.name.orEmpty().startsWith(o.name, ignoreCase = true) } }
    Browse(R.string.addons, offers, R.string.addons_all, onBack, {}, {
        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
            if (addons.busy) LinearProgressIndicator(Modifier.fillMaxWidth())
            for (e in own) {
                Panel {
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                        AddonIcon(addons, e.id)
                        Column(Modifier.weight(1f)) {
                            Text(e.metaData.name ?: e.id, fontWeight = FontWeight.SemiBold)
                            Hint(stringResource(R.string.version_n, e.metaData.version))
                        }
                        Toggle(e.metaData.enabled) { addons.enable(e, it) }
                    }
                    if (e.metaData.enabled) {
                        val secret = e.metaData.allowedInPrivateBrowsing
                        Row(
                            Modifier.fillMaxWidth().toggleable(secret) { addons.allowPrivate(e, it) }.padding(vertical = 6.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Checkbox(secret, null, Modifier.padding(end = 10.dp))
                            Text(stringResource(R.string.in_private_tabs), fontSize = 14.sp)
                        }
                    }
                    Row {
                        if (e.metaData.optionsPageUrl != null && e.metaData.enabled) TextButton({ addons.options(e); onOpen("") }) { Text(stringResource(R.string.tab_settings)) }
                        TextButton({ addons.remove(e) }) { Text(stringResource(R.string.remove_addon), color = MaterialTheme.colorScheme.error) }
                    }
                }
            }
            MainButton(stringResource(R.string.more_addons), Modifier.fillMaxWidth(), R.drawable.ic_external, quiet = true) {
                onOpen("https://addons.mozilla.org/android/")
            }
            Hint(stringResource(R.string.addons_text))
        }
    }) { o ->
        Row(Modifier.fillMaxWidth().padding(vertical = 8.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            Column(Modifier.weight(1f)) {
                Text(o.name, fontWeight = FontWeight.Medium)
                Hint(stringResource(o.text))
            }
            TextButton({ addons.install(o) }, enabled = !addons.busy) { Text(stringResource(R.string.install)) }
        }
    }
}

@Composable
private fun AddonIcon(addons: Addons, id: String) = Box(Modifier.size(32.dp), Alignment.Center) {
    val icon = addons.icons[id]
    if (icon != null) Image(icon.asImageBitmap(), null, Modifier.size(32.dp)) else Glyph(R.drawable.ic_programs)
}

/** The buttons of the add-ons, in the browser's menu. */
@Composable
fun AddonButtons(browser: Browser, onTap: () -> Unit) {
    val addons = browser.addons
    for (e in addons.list) {
        val action = addons.actions[e.id] ?: continue
        if (!e.metaData.enabled || action.enabled == false) continue
        Row(
            Modifier.fillMaxWidth().clickable { onTap(); action.click() }.padding(horizontal = 12.dp, vertical = 8.dp),
            Arrangement.spacedBy(12.dp), Alignment.CenterVertically,
        ) {
            AddonIcon(addons, e.id)
            Text(action.title ?: e.metaData.name ?: e.id, Modifier.weight(1f), maxLines = 1, overflow = TextOverflow.Ellipsis)
            action.badgeText?.takeIf { it.isNotEmpty() }?.let { Hint(it) }
        }
    }
}

/** What an add-on shows after a tap on its button. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun AddonPopup(browser: Browser) {
    val session = browser.addons.popup ?: return
    ModalBottomSheet({ browser.addons.closePopup() }, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true), containerColor = card) {
        // Another add-on's page gets a view of its own.
        key(session) {
            AndroidView(
                { c -> FrameLayout(c).apply { addView(GeckoView(c).apply { setSession(session) }, FrameLayout.LayoutParams(-1, -1)) } },
                Modifier.fillMaxWidth().height(480.dp),
                onRelease = { (it.getChildAt(0) as GeckoView).releaseSession() },
            )
        }
    }
}
