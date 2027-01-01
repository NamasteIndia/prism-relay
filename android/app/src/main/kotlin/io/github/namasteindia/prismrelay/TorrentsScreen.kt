package io.github.namasteindia.prismrelay

import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material3.IconButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

@Composable
fun TorrentsScreen(all: List<Item>, padding: PaddingValues, act: Actions, onShow: (Item) -> Unit) {
    val items = all.filter { it.torrent }
    val set = Downloads.settings
    LazyColumn(
        Modifier.fillMaxSize().padding(padding),
        contentPadding = PaddingValues(start = 16.dp, end = 16.dp, bottom = 96.dp),
    ) {
        item {
            Title(R.string.tab_torrents) {
                IconButton(act::pickTorrent) { Glyph(R.drawable.ic_folder, stringResource(R.string.open_torrent)) }
            }
        }
        item {
            Panel(Modifier.padding(bottom = 8.dp)) {
                Row {
                    Rate(R.string.download, items.sumOf { it.speed }, Modifier.weight(1f))
                    Rate(R.string.upload, items.sumOf { it.uploadSpeed }, Modifier.weight(1f))
                }
            }
        }
        if (items.isEmpty()) item { Empty(R.drawable.ic_torrent, stringResource(R.string.no_torrents_yet), stringResource(R.string.no_torrents_text), 32) }
        items(items, key = { it.id }) { ItemRow(it, act, onShow) }
        item {
            Column(Modifier.padding(top = 14.dp), Arrangement.spacedBy(12.dp)) {
                Heading(R.string.sharing_title)
                ListPanel {
                    Choice(R.drawable.ic_upload, R.string.share_after, R.string.share_after_text, set.share) { Downloads.save(set.copy(share = it)) }
                    if (set.share) {
                        Row(Modifier.padding(start = 52.dp, bottom = 8.dp).horizontalScroll(rememberScrollState()), Arrangement.spacedBy(8.dp)) {
                            for (p in listOf(50, 100, 150, 200, 300)) {
                                Chip(stringResource(R.string.ratio, "%.1f".format(p / 100f)), set.sharePercent == p) { Downloads.save(set.copy(sharePercent = p)) }
                            }
                        }
                    }
                    Choice(R.drawable.ic_proxy, R.string.torrents_relay, R.string.torrents_relay_text, set.torrentRelay) { Downloads.save(set.copy(torrentRelay = it)) }
                }
                Hint(stringResource(R.string.torrents_note))
            }
        }
    }
}

@Composable
private fun Rate(name: Int, speed: Long, modifier: Modifier) = Column(modifier) {
    Hint(stringResource(name))
    Text("${formatSize(LocalContext.current, speed)}/s", fontSize = 22.sp, lineHeight = 28.sp, fontWeight = FontWeight.SemiBold)
}
