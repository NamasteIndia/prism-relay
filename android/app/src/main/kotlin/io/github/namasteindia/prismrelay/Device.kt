package io.github.namasteindia.prismrelay

import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.content.pm.ServiceInfo
import android.net.VpnService
import android.os.Build
import android.os.ParcelFileDescriptor
import android.util.Log
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat
import java.io.File
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** The whole phone through a V2Ray server. */
object Device {
    private const val STOP = "stop"

    var now by mutableStateOf(DeviceState())

    /** The engine's SOCKS port on this phone; the app's own browser goes by it, as the app itself stays outside the tunnel. */
    var port by mutableStateOf<Int?>(null)

    /** Only after the user agreed to Android's question (`VpnService.prepare`). */
    fun start(c: Context) = ContextCompat.startForegroundService(c, Intent(c, DeviceService::class.java))

    fun stop(c: Context) {
        c.startService(stopping(c))
    }

    fun stopping(c: Context): Intent = Intent(c, DeviceService::class.java).setAction(STOP)

    fun isStop(i: Intent?) = i?.action == STOP
}

/** Holds Android's side of the tunnel; the engine on the other end is run by the Rust side. */
class DeviceService : VpnService() {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main)
    private var work: Job? = null
    private var tunnel: ParcelFileDescriptor? = null

    /** Opening and closing the tunnel take turns, and one that was ended meanwhile no longer opens. */
    private val turns = Any()
    private var turn = 0

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (Device.isStop(intent)) {
            end()
            return START_NOT_STICKY
        }
        ServiceCompat.startForeground(
            this, Notices.DEVICE, Notices.device(this, DeviceState("connecting")),
            if (Build.VERSION.SDK_INT >= 34) ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE else 0,
        )
        // Also when Android starts it itself ("Always-on VPN"), and to change the server or the apps.
        val before = work
        before?.cancel()
        work = scope.launch {
            before?.join()
            run()
        }
        return START_STICKY
    }

    private suspend fun run() {
        val mine = synchronized(turns) { ++turn }
        val (port, error) = withContext(Dispatchers.IO) { synchronized(turns) { if (mine == turn) open() else null to null } }
        Device.port = port
        Browser.now()?.proxy()
        if (port == null) {
            Log.w("PrismRelay", "the tunnel didn't open: $error")
            Device.now = DeviceState("failed", error = error)
            return end(keepError = true)
        }
        var shown: String? = null
        while (true) {
            val now = withContext(Dispatchers.IO) { Downloads.device() }
            Device.now = now
            // Without the kill switch the phone goes on without the server. With it the tunnel stays, and leads nowhere.
            if (now.state == "failed" && !Downloads.settings.killSwitch) return end(keepError = true)
            if (now.state != shown) {
                shown = now.state
                Notices.show(this, Notices.DEVICE, Notices.device(this, now))
            }
            delay(1000)
        }
    }

    /** The engine's port, or why there is none. */
    private fun open(): Pair<Int?, String?> {
        if (prepare(this) != null) return null to getString(R.string.vpn_not_allowed)
        val builder = Builder()
            .setSession(getString(R.string.app_name))
            .addAddress("172.19.0.1", 30)
            .addRoute("0.0.0.0", 0)
            // Answered through the server. IPv6 has no route here, so Android blocks it instead of letting it pass by.
            .addDnsServer("8.8.8.8")
            .setMtu(1500)
            .setConfigureIntent(Notices.open(this))
            // The engine's own connections, and the relay's, don't go through themselves.
            .addDisallowedApplication(packageName)
        if (Build.VERSION.SDK_INT >= 29) builder.setMetered(false)
        for (app in Prefs.outside) {
            try {
                builder.addDisallowedApplication(app)
            } catch (_: PackageManager.NameNotFoundException) {
                // Uninstalled since.
            }
        }
        // The old tunnel, if there is one, lasts until the new one takes over: nothing slips by in between.
        val new = builder.establish() ?: return null to getString(R.string.vpn_not_allowed)
        tunnel?.close()
        tunnel = new
        return Downloads.connect(File(applicationInfo.nativeLibraryDir, "libxray.so").path, new.fd)
    }

    private fun end(keepError: Boolean = false) {
        work?.cancel()
        synchronized(turns) {
            turn++
            Downloads.disconnect()
            tunnel?.close()
            tunnel = null
        }
        Device.port = null
        Browser.now()?.proxy()
        if (!keepError) Device.now = DeviceState()
        ServiceCompat.stopForeground(this, ServiceCompat.STOP_FOREGROUND_REMOVE)
        stopSelf()
    }

    /** Another VPN app took over, or the user disconnected it in Android's settings. */
    override fun onRevoke() = end()

    override fun onDestroy() {
        if (tunnel != null || work?.isActive == true) end()
        work?.cancel()
        super.onDestroy()
    }
}
