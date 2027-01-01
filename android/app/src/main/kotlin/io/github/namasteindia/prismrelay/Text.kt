package io.github.namasteindia.prismrelay

import android.content.Context
import android.text.format.DateUtils
import android.text.format.Formatter

fun formatSize(c: Context, bytes: Long): String = Formatter.formatShortFileSize(c, bytes)

/** A size in its two halves, for a large number with a small unit. */
fun sizeParts(c: Context, bytes: Long) =
    formatSize(c, bytes).split(' ', '\u00A0', limit = 2).let { it[0] to it.getOrElse(1) { "" } }

fun formatTime(seconds: Long?): String = seconds?.let(DateUtils::formatElapsedTime) ?: "–"

/** The line under a download's name. */
fun statusText(c: Context, i: Item): String = when (i.status) {
    "waiting" -> c.getString(
        when (i.waitsFor) {
            "wifi" -> R.string.waits_wifi
            "charging" -> R.string.waits_charging
            "night" -> R.string.waits_night
            else -> R.string.waiting
        },
    )
    "running" -> when {
        i.connections == 0 && i.speed == 0L -> c.getString(if (i.torrent) R.string.looking_for_peers else R.string.connecting)
        i.total == null -> c.getString(R.string.progress_unknown, formatSize(c, i.downloaded), formatSize(c, i.speed))
        else -> c.getString(R.string.progress, formatSize(c, i.downloaded), formatSize(c, i.total), formatSize(c, i.speed))
    }
    "paused" -> if (i.total == null) c.getString(R.string.paused)
    else c.getString(R.string.paused_at, "${(i.fraction * 100).toInt()} %")
    "sharing" -> if (i.waitsFor != null) c.getString(R.string.sharing_waits)
    else c.getString(R.string.sharing, "%.2f".format(i.ratio), formatSize(c, i.uploadSpeed))
    "done" -> c.getString(R.string.finished, formatSize(c, i.downloaded))
    else -> i.error ?: c.getString(R.string.failed)
}

/** Minutes since midnight as a time. */
fun clock(minutes: Int): String = "%02d:%02d".format(minutes / 60, minutes % 60)

/** The first link in a text another app shared. */
fun linkIn(text: String): String? =
    Regex("(?:(?:https?|ftps?)://|magnet:\\?)\\S+", RegexOption.IGNORE_CASE).find(text)?.value

/** The site a link leads to. */
fun hostOf(url: String): String = android.net.Uri.parse(url).host?.removePrefix("www.").orEmpty()
