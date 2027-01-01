package io.github.namasteindia.prismrelay

import android.app.AlarmManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.os.Build
import android.util.Log
import androidx.core.content.ContextCompat
import java.time.LocalDateTime
import java.time.LocalTime
import java.time.ZonedDateTime

/** The hours for downloads that wait for the night. */
object Night {
    private fun time(minutes: Int) = LocalTime.of(minutes / 60 % 24, minutes % 60)

    /** Whether a night that begins on this day is one of the chosen ones. Monday is the lowest bit. */
    private fun chosen(s: Settings, day: LocalDateTime) = s.nightDays shr (day.dayOfWeek.value - 1) and 1 == 1

    /** Hours past midnight belong to the evening before, when the night began then. */
    fun isNow(s: Settings, now: LocalDateTime): Boolean {
        val at = now.hour * 60 + now.minute
        return if (s.nightFrom < s.nightTo) at >= s.nightFrom && at < s.nightTo && chosen(s, now)
        else at >= s.nightFrom && chosen(s, now) || at < s.nightTo && chosen(s, now.minusDays(1))
    }

    /** When the next one begins; null when no day is chosen. In the phone's time zone, for the days the clock changes. */
    private fun next(s: Settings, now: ZonedDateTime): ZonedDateTime? =
        (0L..7).map { now.toLocalDate().plusDays(it).atTime(time(s.nightFrom)) }.filter { chosen(s, it) }
            .map { it.atZone(now.zone) }.firstOrNull { it.isAfter(now) }

    private fun alarm(c: Context) = PendingIntent.getBroadcast(
        c, 3, Intent(c, NightReceiver::class.java), PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
    )

    /** Android 12 lets the user take this away, and then starts nothing by itself. */
    fun mayWake(c: Context) = Build.VERSION.SDK_INT < 31 || c.getSystemService(AlarmManager::class.java).canScheduleExactAlarms()

    /** Like [arm] for whatever goes by the night, also when another rule holds it back now. Only while nothing may run. */
    fun armAll(c: Context, later: Boolean = false) {
        if (Downloads.state().allowed) return
        Downloads.conditions(wifi = true, charging = true, night = false)
        arm(c, Downloads.state().items, later)
        Transfer.look(c)
    }

    /** Has Android wake the app when the night begins, if anything waits for it. With [later] not in this night any more. */
    fun arm(c: Context, items: List<Item>, later: Boolean = false) {
        val alarms = c.getSystemService(AlarmManager::class.java)
        if (items.none { it.active && it.waitsFor == "night" }) return alarms.cancel(alarm(c))
        val now = ZonedDateTime.now()
        // In the middle of one, such as after a restart of the phone: an alarm may start downloads, other events may not.
        val at = if (!later && isNow(Downloads.settings, now.toLocalDateTime())) now.plusSeconds(5) else next(Downloads.settings, now) ?: return
        val ms = at.toInstant().toEpochMilli()
        if (mayWake(c)) {
            alarms.setExactAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, ms, alarm(c))
        } else {
            alarms.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, ms, alarm(c))
        }
    }
}

/** The night begins, or the phone was started, got another time, or a new version of the app. */
class NightReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        if (intent.action != null) {
            Transfer.look(context)
            return Night.armAll(context)
        }
        Transfer.look(context)
        val state = Downloads.state()
        if (state.allowed || state.items.none { it.active }) return
        // A data transfer job can't be started from the background; the service can, from an alarm.
        try {
            ContextCompat.startForegroundService(context, Intent(context, TransferService::class.java))
        } catch (e: IllegalStateException) {
            Log.w("PrismRelay", "the night's downloads were refused", e)
        }
    }
}
