package io.github.namasteindia.prismrelay

import android.content.Context
import android.text.format.DateUtils
import android.text.format.Formatter

fun formatSize(c: Context, bytes: Long): String = Formatter.formatShortFileSize(c, bytes)

fun formatTime(seconds: Long?): String = seconds?.let(DateUtils::formatElapsedTime) ?: "–"

/** The line under a download's name. */
fun statusText(c: Context, i: Item): String = when (i.status) {
    "waiting" -> c.getString(R.string.waiting)
    "running" -> when {
        i.connections == 0 && i.speed == 0L -> c.getString(R.string.connecting)
        i.total == null -> c.getString(R.string.progress_unknown, formatSize(c, i.downloaded), formatSize(c, i.speed))
        else -> c.getString(R.string.progress, formatSize(c, i.downloaded), formatSize(c, i.total), formatSize(c, i.speed))
    }
    "paused" -> if (i.total == null) c.getString(R.string.paused)
    else c.getString(R.string.paused_at, "${(i.fraction * 100).toInt()} %")
    "done" -> c.getString(R.string.finished, formatSize(c, i.downloaded))
    else -> i.error ?: c.getString(R.string.failed)
}

/** The first link in a text another app shared. */
fun linkIn(text: String): String? =
    Regex("(?:https?|ftps?)://\\S+", RegexOption.IGNORE_CASE).find(text)?.value
