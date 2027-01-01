package io.github.namasteindia.prismrelay

import android.annotation.SuppressLint
import android.app.Service
import android.app.job.JobInfo
import android.app.job.JobParameters
import android.app.job.JobScheduler
import android.app.job.JobService
import android.content.BroadcastReceiver
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.media.MediaScannerConnection
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import android.os.BatteryManager
import android.os.Build
import android.os.PowerManager
import android.util.Log
import androidx.annotation.RequiresApi
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat
import java.time.LocalDateTime
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

private const val TAG = "PrismRelay"
private const val JOB = 1

/** What keeps the app working with the screen off while there is something to download. */
object Transfer {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)

    /**
     * Starts it unless it is there already. Only while the app is on the screen: Android refuses it
     * otherwise, and the downloads then wait until the app is opened.
     */
    fun start(context: Context, items: List<Item>) {
        if (Build.VERSION.SDK_INT >= 34) {
            // The night is waited for with an alarm.
            if (items.filter { it.alive }.all { it.waitsFor == "night" }) return Night.arm(context, items)
            val jobs = context.getSystemService(JobScheduler::class.java)
            // When everything waits for Wi-Fi, Android starts the job once it is there.
            val wifi = items.filter { it.alive }.all { it.waitsFor == "wifi" }
            val before = jobs.getPendingJob(JOB)
            // Scheduling it again would stop the one that runs, and Android may then start neither. So only for one that
            // waits for too much, not for one that Android is about to start because Wi-Fi came back.
            val tooStrict = !wifi && !unmetered(context) && before?.requiredNetwork?.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_METERED) == true
            if (before != null && !tooStrict) return
            val job = JobInfo.Builder(JOB, ComponentName(context, TransferJob::class.java))
                .setUserInitiated(true)
                .setRequiredNetworkType(if (wifi) JobInfo.NETWORK_TYPE_UNMETERED else JobInfo.NETWORK_TYPE_ANY)
                .build()
            if (jobs.schedule(job) != JobScheduler.RESULT_SUCCESS) Log.w(TAG, "the transfer job was refused")
        } else {
            if (items.filter { it.alive }.all { it.waitsFor == "night" }) return Night.arm(context, items)
            try {
                ContextCompat.startForegroundService(context, Intent(context, TransferService::class.java))
            } catch (e: IllegalStateException) {
                Log.w(TAG, "the transfer service was refused", e)
            }
        }
    }

    private fun unmetered(context: Context): Boolean {
        val net = context.getSystemService(ConnectivityManager::class.java)
        return net.getNetworkCapabilities(net.activeNetwork)?.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_METERED) == true
    }

    /** Tells the Rust side what the rules go by. */
    fun look(context: Context) {
        val wifi = unmetered(context)
        val charging = context.getSystemService(BatteryManager::class.java).isCharging
        Downloads.conditions(wifi, charging, Night.isNow(Downloads.settings, LocalDateTime.now()))
    }

    /** The one that runs the downloads now. A job that is stopped late must not stop its successor's. */
    private var current: Job? = null

    /** Runs the downloads and keeps the notification up to date until none is left. */
    fun follow(context: Context, show: (State) -> Unit, done: () -> Unit): Job {
        val job = scope.launch(start = CoroutineStart.LAZY) { carry(context, show, done) }
        synchronized(this) { current = job }
        job.start()
        return job
    }

    private fun holdOf(job: Job?) = synchronized(this) { if (current === job) Downloads.hold() }

    private suspend fun carry(context: Context, show: (State) -> Unit, done: () -> Unit) {
        look(context)
        Downloads.run()
        var before = Downloads.state()
        while (true) {
            look(context)
            val now = Downloads.state()
            val ended = now.items.filter { i -> !i.active && before.items.any { it.id == i.id && it.active } }
            for (i in ended) {
                if ((i.status == "done" || i.status == "sharing") && i.path != null) {
                    // Gallery and file apps show it from now on.
                    MediaScannerConnection.scanFile(context, arrayOf(i.path), null, null)
                }
                Notices.ended(context, i)
            }
            // A notification that only says "waiting for the night" all day helps nobody: an alarm goes on with it.
            if (now.items.filter { it.alive }.all { it.waitsFor == "night" }) break
            show(now)
            Widget.update(context, now)
            before = now
            // Nothing to show while a rule holds everything back.
            delay(if (now.items.any { it.status == "running" || it.status == "sharing" }) 1000 else 4000)
        }
        Downloads.hold()
        Downloads.state().let {
            Night.arm(context, it.items)
            Widget.update(context, it)
        }
        done()
    }

    /** Android wants it to stop: the files are made safe, and the downloads wait. */
    fun hold(following: Job?, then: () -> Unit = {}) {
        following?.cancel()
        scope.launch {
            following?.join()
            holdOf(following)
            then()
        }
    }
}

/** Android 14 and later: a data transfer the user started, which has no time limit of its own. */
@RequiresApi(34)
@SuppressLint("SpecifyJobSchedulerIdRange")
class TransferJob : JobService() {
    private var following: Job? = null

    override fun onStartJob(params: JobParameters): Boolean {
        val show = { s: State ->
            setNotification(params, Notices.RUNNING, Notices.running(this, s), JOB_END_NOTIFICATION_POLICY_REMOVE)
        }
        // Within a few seconds, or Android stops the job.
        show(Downloads.state())
        following = Transfer.follow(applicationContext, show) { jobFinished(params, false) }
        return true
    }

    /** No network, or the phone needs its resources. True: start it again when it can go on. */
    override fun onStopJob(params: JobParameters): Boolean {
        Log.i(TAG, "the transfer job was stopped, reason ${params.stopReason}")
        Transfer.hold(following)
        return true
    }
}

/** Before Android 14, and for downloads that start at night: a foreground service. */
class TransferService : Service() {
    private var following: Job? = null
    private var awake: PowerManager.WakeLock? = null
    private var timeUp = false

    override fun onBind(intent: Intent?) = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        // Every start has to be answered with a notification, also while it runs.
        try {
            ServiceCompat.startForeground(
                this,
                Notices.RUNNING,
                Notices.running(this, Downloads.state()),
                if (Build.VERSION.SDK_INT >= 29) ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC else 0,
            )
        } catch (e: IllegalStateException) {
            // Restarted in the background, where Android 12 and 13 refuse it.
            Log.w(TAG, "the transfer service can't run now", e)
            stopSelf()
            return START_NOT_STICKY
        }
        if (following?.isActive != true) {
            awake = awake ?: getSystemService(PowerManager::class.java)
                .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "PrismRelay:downloads")
                .apply { setReferenceCounted(false) }
            hold()
            val show: (State) -> Unit = { s ->
                Notices.update(this, s)
                // The phone may sleep while a rule holds everything back.
                val held = s.items.filter { it.alive }.all { it.waitsFor != null }
                if (held) awake?.release() else hold()
            }
            following = Transfer.follow(applicationContext, show) { stopSelf() }
        }
        return START_STICKY
    }

    @SuppressLint("WakelockTimeout") // Released when the last download ends, in onDestroy.
    private fun hold() {
        if (awake?.isHeld == false) awake?.acquire()
    }

    /** Android 15 and later allow six hours a day in the background. What is left goes on with the next start. */
    override fun onTimeout(startId: Int, fgsType: Int) {
        Log.i(TAG, "the transfer service's time is up")
        timeUp = true
        stopSelf()
    }

    override fun onDestroy() {
        val lock = awake
        val c = applicationContext
        Transfer.hold(following) {
            lock?.release()
            if (timeUp) Night.armAll(c, later = true)
        }
        super.onDestroy()
    }
}

/** "Pause" in the notification. */
class PauseReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        Downloads.state().items.filter { it.alive }.forEach { Downloads.pause(it.id) }
    }
}
