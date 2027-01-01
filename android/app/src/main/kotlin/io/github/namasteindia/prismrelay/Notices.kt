package io.github.namasteindia.prismrelay

import android.Manifest
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.ContextCompat

/** The notifications. */
object Notices {
    const val RUNNING = 1
    private const val ENDED = 2
    const val DEVICE = 3

    fun createChannels(c: Context) {
        val m = c.getSystemService(NotificationManager::class.java)
        m.createNotificationChannel(
            NotificationChannel("running", c.getString(R.string.channel_running), NotificationManager.IMPORTANCE_LOW),
        )
        m.createNotificationChannel(
            NotificationChannel("device", c.getString(R.string.whole_device), NotificationManager.IMPORTANCE_LOW),
        )
        m.createNotificationChannel(
            NotificationChannel("ended", c.getString(R.string.channel_finished), NotificationManager.IMPORTANCE_DEFAULT),
        )
    }

    fun open(c: Context): PendingIntent = PendingIntent.getActivity(
        c, 0, Intent(c, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
    )

    private fun builder(c: Context, channel: String) = NotificationCompat.Builder(c, channel)
        .setSmallIcon(R.drawable.ic_mono)
        .setColor(0xFF6461F2.toInt())
        .setContentIntent(open(c))

    /** The whole phone's connection. */
    fun device(c: Context, s: DeviceState): Notification {
        val stop = PendingIntent.getService(c, 0, Device.stopping(c), PendingIntent.FLAG_IMMUTABLE)
        val title = when (s.state) {
            "on" -> R.string.device_on
            "failed" -> R.string.device_failed
            else -> R.string.device_connecting
        }
        return builder(c, "device")
            .setContentTitle(c.getString(title))
            .setContentText(if (s.state == "failed") c.getString(R.string.internet_blocked) else null)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .setForegroundServiceBehavior(NotificationCompat.FOREGROUND_SERVICE_IMMEDIATE)
            .addAction(R.drawable.ic_power, c.getString(R.string.disconnect), stop)
            .build()
    }

    fun running(c: Context, s: State): Notification {
        val active = s.items.filter { it.active }.ifEmpty { s.items.filter { it.alive } }
        val sharing = active.isNotEmpty() && active.all { it.status == "sharing" }
        val one = active.singleOrNull()
        val known = active.filter { it.total != null }
        val total = known.sumOf { it.total!! }
        val pause = PendingIntent.getBroadcast(c, 0, Intent(c, PauseReceiver::class.java), PendingIntent.FLAG_IMMUTABLE)
        return builder(c, "running")
            .setContentTitle(if (active.isNotEmpty() && active.all { it.waitsFor != null }) statusText(c, active[0]) else one?.name ?: c.resources.getQuantityString(if (sharing) R.plurals.sharing_torrents else R.plurals.downloading, active.size, active.size))
            .setContentText(one?.let { statusText(c, it) } ?: "${formatSize(c, if (sharing) active.sumOf { it.uploadSpeed } else s.speed)}/s")
            .setProgress(1000, if (total > 0) (known.sumOf { it.downloaded } * 1000 / total).toInt() else 0, total == 0L)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .setForegroundServiceBehavior(NotificationCompat.FOREGROUND_SERVICE_IMMEDIATE)
            .addAction(R.drawable.ic_pause, c.getString(R.string.pause_all), pause)
            .build()
    }

    fun update(c: Context, s: State) = post(c, null, RUNNING, running(c, s))

    fun show(c: Context, id: Int, n: Notification) = post(c, null, id, n)

    /** A download finished or failed. Nothing when the user paused or removed it. */
    fun ended(c: Context, i: Item) {
        val title = when (i.status) {
            "done", "sharing" -> R.string.download_finished
            "failed" -> R.string.download_failed
            else -> return
        }
        val n = builder(c, "ended")
            .setContentTitle(c.getString(title))
            .setContentText(i.name)
            .setAutoCancel(true)
            .build()
        post(c, i.id, ENDED, n)
    }

    private fun post(c: Context, tag: String?, id: Int, n: Notification) {
        val allowed = Build.VERSION.SDK_INT < 33 ||
            ContextCompat.checkSelfPermission(c, Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED
        if (allowed) NotificationManagerCompat.from(c).notify(tag, id, n)
    }
}
