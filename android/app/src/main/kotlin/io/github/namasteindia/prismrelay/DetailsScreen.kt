package io.github.namasteindia.prismrelay

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/** A full page under the status bar, above the tabs. */
@Composable
fun Page(title: String, onBack: () -> Unit, menu: @Composable () -> Unit = {}, content: @Composable () -> Unit) =
    Surface(Modifier.fillMaxSize()) {
        Column(Modifier.statusBarsPadding().padding(horizontal = 16.dp)) {
            BackTitle(title, onBack) { menu() }
            Column(
                Modifier.weight(1f).verticalScroll(rememberScrollState()).navigationBarsPadding().padding(bottom = 20.dp),
                Arrangement.spacedBy(12.dp),
            ) { content() }
        }
    }

private val PartColors = listOf(
    Color(0xFF8B7BFF), Color(0xFF6A8CFF), Color(0xFF2ED3A9), Color(0xFF2FCBE6),
    Color(0xFFF2C14E), Color(0xFF7AD66A), Color(0xFF46A8FF), Color(0xFFFF7F8F),
)

@Composable
fun DetailsScreen(item: Item, speeds: List<Long>, onBack: () -> Unit, act: Actions) {
    val c = LocalContext.current
    var limiting by remember { mutableStateOf(false) }
    Page(stringResource(R.string.details), onBack, { Menu(item, onBack, act) }) {
        Row(Modifier.padding(vertical = 4.dp), Arrangement.spacedBy(16.dp), Alignment.CenterVertically) {
            Ring(if (item.status == "done") 1f else item.fraction)
            Column {
                Text(item.name, fontSize = 16.sp, fontWeight = FontWeight.SemiBold, lineHeight = 21.sp, maxLines = 3, overflow = TextOverflow.MiddleEllipsis)
                Spacer(Modifier.height(6.dp))
                val size = formatSize(c, item.downloaded)
                Hint(
                    when {
                        item.status != "running" -> statusText(c, item)
                        item.total != null -> stringResource(R.string.size_of, size, formatSize(c, item.total))
                        else -> size
                    },
                )
                if (item.status == "running" && item.secondsLeft != null) Hint(stringResource(R.string.left, formatTime(item.secondsLeft)))
            }
        }
        if (item.status == "running") {
            Panel {
                val (number, unit) = sizeParts(c, item.speed)
                Row(verticalAlignment = Alignment.Bottom, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text(number, fontSize = 32.sp, lineHeight = 36.sp, fontWeight = FontWeight.SemiBold, letterSpacing = (-.8).sp)
                    Text("$unit/s", Modifier.padding(bottom = 5.dp), muted, fontSize = 13.sp)
                }
                Graph(speeds)
            }
            if (item.parts.isNotEmpty()) {
                Panel {
                    Text(stringResource(R.string.connections_now, item.parts.size), Modifier.padding(bottom = 12.dp), fontWeight = FontWeight.SemiBold)
                    Column(verticalArrangement = Arrangement.spacedBy(9.dp)) {
                        item.parts.withIndex().chunked(2).forEach { row ->
                            Row(horizontalArrangement = Arrangement.spacedBy(14.dp)) {
                                for ((n, part) in row) Bar(part, Modifier.weight(1f), 5.dp, SolidColor(PartColors[n % PartColors.size]))
                                if (row.size == 1) Spacer(Modifier.weight(1f))
                            }
                        }
                    }
                }
            }
        }
        if (item.torrent) {
            Panel {
                Row {
                    for ((name, value) in listOf(R.string.peers to "${item.connections}", R.string.uploaded to formatSize(c, item.uploaded), R.string.ratio_name to "%.2f".format(item.ratio))) {
                        Column(Modifier.weight(1f)) {
                            Hint(stringResource(name))
                            Text(value, fontSize = 18.sp, fontWeight = FontWeight.SemiBold)
                        }
                    }
                }
            }
        }
        if (item.status != "waiting" && !item.torrent) {
            val region = Regions.find(item.region)
            Panel {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    if (item.relayed && region != null) Text(region.flag, fontSize = 22.sp)
                    else Glyph(if (item.relayed) R.drawable.ic_proxy else R.drawable.ic_globe, tint = MaterialTheme.colorScheme.primary)
                    Column(Modifier.weight(1f)) {
                        Text(stringResource(if (item.relayed) R.string.through_relay else R.string.route_direct), fontWeight = FontWeight.SemiBold)
                        Hint(
                            if (!item.relayed) hostOf(item.url)
                            else listOfNotNull(region?.name ?: stringResource(R.string.near_you), item.colo?.takeIf { it.length == 3 }).joinToString(", "),
                        )
                    }
                    if (item.relayed) Dot(MaterialTheme.colorScheme.tertiary)
                }
            }
        }
        Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            val (icon, name) = mainAction(item)
            MainButton(stringResource(name), Modifier.weight(1f), icon) { act.toggle(item) }
            if (item.status == "done" && !item.torrent) {
                MainButton(stringResource(R.string.share), Modifier.weight(1f), R.drawable.ic_external, quiet = true) { act.share(item) }
            } else if (!item.torrent) {
                MainButton(stringResource(R.string.limit_speed), Modifier.weight(1f), R.drawable.ic_speed_limiter, quiet = true) { limiting = true }
            }
        }
        if (item.limit > 0) Hint(stringResource(R.string.limited_to, formatSize(c, item.limit)))
        if (!item.torrent) Hint(item.url)
    }
    if (limiting) LimitDialog(item.limit, { limiting = false }) { act.limit(item, it) }
}

@Composable
private fun Menu(item: Item, onBack: () -> Unit, act: Actions) {
    var open by remember { mutableStateOf(false) }
    val c = LocalContext.current
    Box {
        IconButton({ open = true }) { Glyph(R.drawable.ic_more_vertical, stringResource(R.string.more)) }
        DropdownMenu(open, { open = false }, containerColor = card2) {
            if (item.url.isNotEmpty()) Entry(R.string.copy_link) { open = false; copy(c, item.url) }
            Entry(R.string.remove) { open = false; onBack(); act.remove(item, false) }
            if (item.status == "done" || item.status == "sharing") Entry(R.string.delete, danger = true) { open = false; onBack(); act.remove(item, true) }
        }
    }
}

@Composable
private fun Ring(fraction: Float) = Box(Modifier.size(112.dp), Alignment.Center) {
    val track = card2
    Canvas(Modifier.size(103.dp)) {
        val line = Stroke(9.dp.toPx(), cap = StrokeCap.Round)
        val at = Offset(line.width / 2, line.width / 2)
        val size = Size(size.width - line.width, size.height - line.width)
        drawArc(track, 0f, 360f, false, at, size, style = line)
        if (fraction > 0) drawArc(Color(0xFF7C78FF), -90f, 360f * fraction, false, at, size, style = line)
    }
    Text("${(fraction * 100).toInt()}%", fontSize = 24.sp, fontWeight = FontWeight.SemiBold)
}

/** The last half minute's speed. */
@Composable
private fun Graph(speeds: List<Long>) {
    val line = MaterialTheme.colorScheme.primary
    val area = MaterialTheme.colorScheme.secondaryContainer
    Canvas(Modifier.fillMaxWidth().height(70.dp).padding(top = 8.dp)) {
        if (speeds.size < 2) return@Canvas
        val top = speeds.max().coerceAtLeast(1) * 1.15f
        val step = size.width / (SPEEDS - 1)
        val from = size.width - step * (speeds.size - 1)
        fun y(v: Long) = size.height * (1 - v / top)
        val path = Path()
        path.moveTo(from, y(speeds[0]))
        for (n in 1 until speeds.size) {
            val x = from + step * n
            path.cubicTo(x - step / 2, y(speeds[n - 1]), x - step / 2, y(speeds[n]), x, y(speeds[n]))
        }
        val under = Path().apply {
            addPath(path)
            lineTo(size.width, size.height)
            lineTo(from, size.height)
            close()
        }
        drawPath(under, area)
        drawPath(path, line, style = Stroke(2.dp.toPx(), join = StrokeJoin.Round))
    }
}
