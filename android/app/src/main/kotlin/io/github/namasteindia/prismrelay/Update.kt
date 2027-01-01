package io.github.namasteindia.prismrelay

import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageInstaller
import android.content.pm.PackageManager
import android.os.Build
import android.util.Log
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import java.io.File
import java.io.IOException
import java.net.HttpURLConnection
import java.net.URL
import java.security.MessageDigest
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONArray

private const val TAG = "PrismRelay"
private const val DAY = 24 * 60 * 60 * 1000L

data class NewVersion(val name: String, val code: Int, val url: String, val size: Long, val sha256: String)

/**
 * New versions from the repository's releases. Looking for one happens by itself, once a day while the app is in use; it is
 * downloaded and installed only when the user taps Update. Android installs it only when it has this app's signature.
 */
object Update {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main)

    var found by mutableStateOf<NewVersion?>(null)
        private set

    /** How much of it is downloaded, 0 to 1. Null while nothing is. */
    var progress by mutableStateOf<Float?>(null)
        private set
    var checking by mutableStateOf(false)
        private set

    /** What to say about the last try, if anything. */
    var message by mutableStateOf<Int?>(null)

    fun daily() {
        if (Prefs.autoUpdate && found == null && System.currentTimeMillis() - Prefs.updateChecked !in 0..DAY) check(asked = false)
    }

    fun check(asked: Boolean) {
        if (checking || progress != null) return
        checking = true
        message = null
        scope.launch {
            try {
                found = withContext(Dispatchers.IO) { newest() }
                // A version that waits is looked up again at the next start, as nothing else remembers it.
                Prefs.updateChecked = if (found == null) System.currentTimeMillis() else 0
                if (asked && found == null) message = R.string.up_to_date
            } catch (e: Exception) {
                Log.w(TAG, "no answer about updates: $e")
                if (asked) message = R.string.update_unknown
            } finally {
                checking = false
            }
        }
    }

    private fun connect(url: String): HttpURLConnection {
        Log.i(TAG, "connection: ${URL(url).host}, for updates")
        val c = URL(url).openConnection() as HttpURLConnection
        c.connectTimeout = 15_000
        c.readTimeout = 30_000
        c.setRequestProperty("User-Agent", "Prism/${BuildConfig.VERSION_NAME}")
        if (c.responseCode != 200) throw IOException("the server answered ${c.responseCode}")
        return c
    }

    /** The newest version above this one. Its number is in the file's name (.github/workflows/android-apk.yml). */
    private fun newest(): NewVersion? {
        val releases = JSONArray(connect(BuildConfig.UPDATES).inputStream.use { it.reader().readText() })
        val name = Regex("Prism-Relay_(\\d+)\\.(\\d{1,3})\\.(\\d{1,3})_android\\.apk")
        return (0 until releases.length()).flatMap { n ->
            val files = releases.getJSONObject(n).getJSONArray("assets")
            (0 until files.length()).mapNotNull { f ->
                val file = files.getJSONObject(f)
                val (a, b, c) = name.matchEntire(file.getString("name"))?.destructured ?: return@mapNotNull null
                // GitHub gives every file's checksum.
                val sum = file.optString("digest").removePrefix("sha256:").takeIf { it.length == 64 } ?: return@mapNotNull null
                NewVersion("$a.$b.$c", a.toInt() * 1_000_000 + b.toInt() * 1_000 + c.toInt(), file.getString("browser_download_url"), file.getLong("size"), sum)
            }
        }.filter { it.code > BuildConfig.VERSION_CODE }.maxByOrNull { it.code }
    }

    fun install(c: Context) {
        val new = found ?: return
        if (progress != null) return
        val app = c.applicationContext
        progress = 0f
        message = null
        scope.launch {
            try {
                withContext(Dispatchers.IO) {
                    val file = File(app.cacheDir, "update.apk")
                    try {
                        fetch(new, file)
                        hand(app, file)
                    } finally {
                        file.delete()
                    }
                }
            } catch (e: Exception) {
                Log.w(TAG, "the update failed: $e")
                message = R.string.update_failed
            } finally {
                progress = null
            }
        }
    }

    private fun fetch(new: NewVersion, file: File) {
        val sum = MessageDigest.getInstance("SHA-256")
        var done = 0L
        connect(new.url).inputStream.use { from ->
            file.outputStream().use { to ->
                val part = ByteArray(1 shl 16)
                while (true) {
                    val n = from.read(part)
                    if (n < 0) break
                    sum.update(part, 0, n)
                    to.write(part, 0, n)
                    done += n
                    if (done > new.size) throw IOException("larger than announced")
                    progress = done.toFloat() / new.size
                }
            }
        }
        val got = sum.digest().joinToString("") { "%02x".format(it) }
        if (got != new.sha256) throw IOException("the file is damaged")
    }

    /** Gives the file to Android, which checks its signature and asks the user when it has to. */
    private fun hand(c: Context, file: File) {
        val info = c.packageManager.getPackageArchiveInfo(file.path, 0)
        if (info?.packageName != c.packageName) throw IOException("it isn't this app")
        val installer = c.packageManager.packageInstaller
        val params = PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL)
        params.setAppPackageName(c.packageName)
        params.setSize(file.length())
        if (Build.VERSION.SDK_INT >= 31) params.setRequireUserAction(PackageInstaller.SessionParams.USER_ACTION_NOT_REQUIRED)
        val id = installer.createSession(params)
        try {
            installer.openSession(id).use { session ->
                session.openWrite("app", 0, file.length()).use { to ->
                    file.inputStream().use { it.copyTo(to) }
                    session.fsync(to)
                }
                // Android adds the result to it, so it has to be mutable.
                val flags = PendingIntent.FLAG_UPDATE_CURRENT or if (Build.VERSION.SDK_INT >= 31) PendingIntent.FLAG_MUTABLE else 0
                session.commit(PendingIntent.getBroadcast(c, id, Intent(c, UpdateReceiver::class.java), flags).intentSender)
            }
        } catch (e: Exception) {
            installer.abandonSession(id)
            throw e
        }
    }
}

/** Hears from Android how the installation goes. */
class UpdateReceiver : BroadcastReceiver() {
    override fun onReceive(c: Context, intent: Intent) {
        when (val status = intent.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE)) {
            PackageInstaller.STATUS_PENDING_USER_ACTION -> {
                @Suppress("DEPRECATION")
                val ask = intent.getParcelableExtra<Intent>(Intent.EXTRA_INTENT) ?: return
                try {
                    c.startActivity(ask.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
                } catch (e: Exception) {
                    Log.w(TAG, "Android's question can't be shown: $e")
                }
            }
            PackageInstaller.STATUS_SUCCESS, PackageInstaller.STATUS_FAILURE_ABORTED -> {}
            else -> {
                Log.w(TAG, "the update wasn't installed: $status ${intent.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE)}")
                Update.message = R.string.update_failed
            }
        }
    }
}

/** Above the downloads while there is a newer version. */
@Composable
fun UpdateBanner() {
    val new = Update.found ?: return
    val c = LocalContext.current
    val progress = Update.progress
    Panel(Modifier.padding(bottom = 12.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            Text(stringResource(R.string.update_ready, new.name), Modifier.weight(1f), fontWeight = FontWeight.SemiBold)
            if (progress == null) Chip(stringResource(R.string.update), true) { Update.install(c) }
        }
        if (progress != null) Bar(progress, Modifier.padding(top = 12.dp))
        else Hint(stringResource(Update.message ?: R.string.update_text, formatSize(c, new.size)))
    }
}

/** In Settings: whether to look by itself, and looking now. */
@Composable
fun UpdateSettings() = ListPanel {
    Choice(R.drawable.ic_download, R.string.auto_update, R.string.auto_update_text, Prefs.autoUpdate) { Prefs.autoUpdate = it }
    val found = Update.found
    Line(
        R.drawable.ic_info, stringResource(R.string.check_updates),
        when {
            Update.checking -> stringResource(R.string.checking_updates)
            found != null -> stringResource(R.string.update_ready, found.name)
            else -> Update.message?.let { stringResource(it) } ?: stringResource(R.string.version, BuildConfig.VERSION_NAME)
        },
        { Update.check(asked = true) },
    )
}
