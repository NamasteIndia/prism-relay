package io.github.namasteindia.prismrelay

import android.app.PendingIntent
import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProvider
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.os.Build
import android.service.quicksettings.Tile
import android.service.quicksettings.TileService
import android.view.View
import android.widget.RemoteViews
import android.widget.Toast

/** The home screen widget: speed and the first downloads. */
class Widget : AppWidgetProvider() {
    override fun onUpdate(context: Context, manager: AppWidgetManager, ids: IntArray) {
        manager.updateAppWidget(ids, view(context, Downloads.state()))
    }

    companion object {
        private val Rows = listOf(
            Triple(R.id.row1, R.id.name1, R.id.bar1), Triple(R.id.row2, R.id.name2, R.id.bar2), Triple(R.id.row3, R.id.name3, R.id.bar3),
        )
        private val Percents = listOf(R.id.percent1, R.id.percent2, R.id.percent3)

        /** Android asks whether to put it on the home screen. */
        fun pin(c: Context) {
            val manager = AppWidgetManager.getInstance(c)
            if (manager?.isRequestPinAppWidgetSupported == true) {
                manager.requestPinAppWidget(ComponentName(c, Widget::class.java), null, null)
            } else {
                Toast.makeText(c, R.string.widget_by_hand, Toast.LENGTH_LONG).show()
            }
        }

        fun update(c: Context, s: State) {
            val manager = AppWidgetManager.getInstance(c) ?: return
            val ids = manager.getAppWidgetIds(ComponentName(c, Widget::class.java))
            if (ids.isNotEmpty()) manager.updateAppWidget(ids, view(c, s))
        }

        private fun view(c: Context, s: State) = RemoteViews(c.packageName, R.layout.widget).apply {
            val (number, unit) = sizeParts(c, s.speed)
            setTextViewText(R.id.speed, number)
            setTextViewText(R.id.unit, "$unit/s")
            val region = Regions.find(Downloads.settings.region)
            setTextViewText(
                R.id.route,
                if (!s.relayOn) c.getString(R.string.route_direct) else region?.run { city.ifEmpty { name } } ?: c.getString(R.string.tab_relay),
            )
            val shown = s.items.filter { it.active || it.status == "paused" }.take(Rows.size)
            setViewVisibility(R.id.empty, if (shown.isEmpty()) View.VISIBLE else View.GONE)
            Rows.forEachIndexed { n, (row, name, bar) ->
                val item = shown.getOrNull(n)
                setViewVisibility(row, if (item == null) View.GONE else View.VISIBLE)
                if (item != null) {
                    setTextViewText(name, item.name)
                    setTextViewText(Percents[n], "${(item.fraction * 100).toInt()}%")
                    setProgressBar(bar, 1000, (item.fraction * 1000).toInt(), false)
                }
            }
            val open = PendingIntent.getActivity(c, 1, Intent(c, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE)
            setOnClickPendingIntent(R.id.widget, open)
        }
    }
}

/** The relay's switch in the Quick Settings. */
class RelayTile : TileService() {
    override fun onStartListening() = show()

    private fun show() {
        val set = Downloads.settings
        val on = set.relayOn && set.relayAddress.isNotBlank()
        qsTile?.apply {
            state = if (on) Tile.STATE_ACTIVE else Tile.STATE_INACTIVE
            label = getString(R.string.app_name)
            if (Build.VERSION.SDK_INT >= 29) {
                subtitle = if (on) Regions.find(set.region)?.name ?: getString(R.string.near_you) else getString(R.string.off)
            }
            updateTile()
        }
    }

    override fun onClick() {
        val set = Downloads.settings
        if (set.relayAddress.isBlank()) {
            val intent = Intent(this, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            if (Build.VERSION.SDK_INT >= 34) {
                startActivityAndCollapse(PendingIntent.getActivity(this, 2, intent, PendingIntent.FLAG_IMMUTABLE))
            } else {
                @Suppress("DEPRECATION", "StartActivityAndCollapseDeprecated")
                startActivityAndCollapse(intent)
            }
            return
        }
        Downloads.save(set.copy(relayOn = !set.relayOn))
        Widget.update(this, Downloads.state())
        show()
    }
}
