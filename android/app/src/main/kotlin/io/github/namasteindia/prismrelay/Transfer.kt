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
import android.os.Build
import android.os.PowerManager
import android.util.Log
import androidx.annotation.RequiresApi
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat
import kotlinx.coroutines.CoroutineScope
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
    fun start(context: Context) {
        if (Build.VERSION.SDK_INT >= 34) {
            val jobs = context.getSystemService(JobScheduler::class.java)
            // Scheduling it again would stop the one that runs.
            if (jobs.getPendingJob(JOB) != null) return
            val job = JobInfo.Builder(JOB, ComponentName(context, TransferJob::class.java))
                .setUserInitiated(true)
                .setRequiredNetworkType(JobInfo.NETWORK_TYPE_ANY)
                .build()
            if (jobs.schedule(job) != JobScheduler.RESULT_SUCCESS) Log.w(TAG, "the transfer job was refused")
        } else {
            try {
                ContextCompat.startForegroundService(context, Intent(context, TransferService::class.java))
            } catch (e: IllegalStateException) {
                Log.w(TAG, "the transfer service was refused", e)
            }
        }
    }

    /** Runs the downloads and keeps the notification up to date until none is left. */
    fun follow(context: Context, show: (State) -> Unit, done: () -> Unit): Job = scope.launch {
        Downloads.run()
        var before = Downloads.state()
        while (true) {
            val now = Downloads.state()
            val ended = now.items.filter { i -> !i.active && before.items.any { it.id == i.id && it.active } }
            for (i in ended) {
                if (i.status == "done" && i.path != null) {
                    // Gallery and file apps show it from now on.
                    MediaScannerConnection.scanFile(context, arrayOf(i.path), null, null)
                }
                Notices.ended(context, i)
            }
            if (now.items.none { it.active }) break
            show(now)
            before = now
            delay(1000)
        }
        Downloads.hold()
        done()
    }

    /** Android wants it to stop: the files are made safe, and the downloads wait. */
    fun hold(following: Job?, then: () -> Unit = {}) {
        following?.cancel()
        scope.launch {
            following?.join()
            Downloads.hold()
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

/** Before Android 14: a foreground service. */
class TransferService : Service() {
    private var following: Job? = null
    private var awake: PowerManager.WakeLock? = null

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
            @SuppressLint("WakelockTimeout") // Released when the last download ends, in onDestroy.
            awake?.acquire()
            following = Transfer.follow(applicationContext, { Notices.update(this, it) }) { stopSelf() }
        }
        return START_STICKY
    }

    override fun onDestroy() {
        val lock = awake
        Transfer.hold(following) { lock?.release() }
        super.onDestroy()
    }
}

/** "Pause" in the notification. */
class PauseReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        Downloads.state().items.filter { it.active }.forEach { Downloads.pause(it.id) }
    }
}
