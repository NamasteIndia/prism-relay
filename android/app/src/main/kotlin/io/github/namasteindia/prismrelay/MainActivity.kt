package io.github.namasteindia.prismrelay

import android.Manifest
import android.content.ActivityNotFoundException
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.net.VpnService
import android.os.Build
import android.os.Bundle
import android.provider.DocumentsContract
import android.provider.OpenableColumns
import android.provider.Settings.ACTION_APP_NOTIFICATION_SETTINGS
import android.provider.Settings.EXTRA_APP_PACKAGE
import android.webkit.MimeTypeMap
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.core.content.ContextCompat
import androidx.core.content.FileProvider
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.lifecycleScope
import androidx.lifecycle.repeatOnLifecycle
import java.io.File
import java.util.UUID
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.mozilla.geckoview.GeckoView

/** Points of the speed graph, one every half second. */
const val SPEEDS = 60

/** Far above what .torrent files have. */
private const val MOST_TORRENT = 32 shl 20

class MainActivity : ComponentActivity(), Actions, BrowserHost {
    private var state by mutableStateOf(State())
    private var speeds by mutableStateOf<Map<String, List<Long>>>(emptyMap())
    private var tab by mutableIntStateOf(DOWNLOADS)

    /** The link in the New download sheet; null while it is closed. */
    private var adding by mutableStateOf<NewLink?>(null)
    private val browser by lazy { Browser.of(this) }

    /** Shows the browser's pages. Made when the first one opens. */
    override val view by lazy {
        hasView = true
        GeckoView(this).apply { setActivityContextDelegate { this@MainActivity } }
    }
    private var hasView = false
    override val activity get() = this

    /** Refused permissions are no reason to stop: downloads run without a visible notification too. */
    private val ask = registerForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) { refresh() }
    private val pick = registerForActivityResult(ActivityResultContracts.StartActivityForResult()) {
        val one = it.data?.data
        val several = it.data?.clipData?.run { List(itemCount) { n -> getItemAt(n).uri } }
        picked?.invoke(if (it.resultCode != RESULT_OK) emptyList() else several ?: listOfNotNull(one))
        picked = null
    }
    private var picked: ((List<Uri>) -> Unit)? = null
    private val allow = registerForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) {
        allowed?.invoke(it.values.all { yes -> yes })
        allowed = null
    }
    private var allowed: ((Boolean) -> Unit)? = null

    override fun pickFile(intent: Intent, then: (List<Uri>) -> Unit) {
        picked?.invoke(emptyList())
        picked = then
        if (runCatching { pick.launch(intent) }.isFailure) {
            picked = null
            then(emptyList())
        }
    }

    override fun permissions(names: Array<String>, then: (Boolean) -> Unit) {
        if (names.all(::granted)) return then(true)
        allowed?.invoke(false)
        allowed = then
        allow.launch(names)
    }

    private val pickTorrent = registerForActivityResult(ActivityResultContracts.OpenDocument()) { if (it != null) openTorrent(it) }
    private val allowVpn = registerForActivityResult(ActivityResultContracts.StartActivityForResult()) {
        if (it.resultCode == RESULT_OK) Device.start(this)
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        adding = savedInstanceState?.getString("adding")?.let {
            NewLink(it, savedInstanceState.getString("name").orEmpty(), file = savedInstanceState.getString("file"))
        }
        tab = savedInstanceState?.getInt("tab") ?: DOWNLOADS
        if (savedInstanceState == null) take(intent)
        browser.host = this
        setContent {
            PrismTheme {
                AppScreen(state, speeds, adding, browser, tab, { tab = it }, this)
                Fullscreen()
            }
        }
        lifecycleScope.launch {
            repeatOnLifecycle(Lifecycle.State.STARTED) {
                while (true) {
                    refresh(tick = true)
                    delay(500)
                }
            }
        }
    }

    /** A page that fills the screen, such as with a video: without the phone's bars too. */
    @Composable
    private fun Fullscreen() {
        if (!browser.full || tab != BROWSER) return
        DisposableEffect(Unit) {
            val bars = WindowCompat.getInsetsController(window, window.decorView)
            bars.systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
            bars.hide(WindowInsetsCompat.Type.systemBars())
            onDispose { bars.show(WindowInsetsCompat.Type.systemBars()) }
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        take(intent)
    }

    override fun onSaveInstanceState(outState: Bundle) {
        super.onSaveInstanceState(outState)
        outState.putString("adding", adding?.url)
        outState.putString("name", adding?.name)
        outState.putString("file", adding?.file)
        outState.putInt("tab", tab)
    }

    override fun onStart() {
        super.onStart()
        browser.host = this
        browser.active(true)
        Update.daily()
    }

    override fun onStop() {
        super.onStop()
        browser.active(false)
    }

    override fun onDestroy() {
        if (browser.host === this) {
            if (hasView) view.releaseSession()
            browser.host = null
        }
        super.onDestroy()
    }

    private fun take(intent: Intent) {
        if (intent.action == Intent.ACTION_SEND) {
            val text = intent.getStringExtra(Intent.EXTRA_TEXT).orEmpty()
            // Someone who shares a link knows what they want: the tutorial comes after it.
            offer(NewLink(linkIn(text) ?: text))
        }
        val data = intent.data
        if (intent.action == Intent.ACTION_VIEW && data != null) {
            if (data.scheme == "magnet") offer(NewLink(data.toString())) else openTorrent(data)
        }
    }

    /** Copies a .torrent file into the app's own folder, as it may be gone later, and shows it in the sheet. */
    private fun openTorrent(from: Uri) {
        lifecycleScope.launch {
            val link = withContext(Dispatchers.IO) {
                runCatching {
                    val name = contentResolver.query(from, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)
                        ?.use { if (it.moveToFirst()) it.getString(0) else null } ?: "Torrent"
                    val folder = File(filesDir, "torrents").apply { mkdirs() }
                    val file = File(folder, "${UUID.randomUUID()}.torrent")
                    contentResolver.openInputStream(from)!!.use { input ->
                        val bytes = ByteArray(MOST_TORRENT + 1)
                        var size = 0
                        while (size < bytes.size) {
                            val n = input.read(bytes, size, bytes.size - size)
                            if (n < 0) break
                            size += n
                        }
                        // Every torrent is a dictionary in BitTorrent's own notation.
                        require(size in 1..MOST_TORRENT && bytes[0] == 'd'.code.toByte())
                        file.writeBytes(bytes.copyOf(size))
                    }
                    NewLink("", name.removeSuffix(".torrent"), file = file.path)
                }.getOrNull()
            }
            if (link != null) offer(link) else Toast.makeText(this@MainActivity, R.string.not_a_torrent, Toast.LENGTH_LONG).show()
        }
    }

    override fun pickTorrent() {
        // Many apps don't know the type of these files.
        runCatching { pickTorrent.launch(arrayOf("application/x-bittorrent", "application/octet-stream")) }
    }

    override fun device(on: Boolean) {
        if (!on) return Device.stop(this)
        // Android asks once whether this app may.
        val question = VpnService.prepare(this)
        if (question != null) allowVpn.launch(question) else Device.start(this)
    }

    private fun refresh(tick: Boolean = false) {
        lifecycleScope.launch {
            val now = withContext(Dispatchers.IO) {
                Transfer.look(this@MainActivity)
                Downloads.state()
            }
            state = now
            if (tick) {
                speeds = now.items.filter { it.status == "running" }
                    .associate { it.id to (speeds[it.id].orEmpty() + it.speed).takeLast(SPEEDS) }
            }
            val waiting = now.items.any { it.alive } && !now.allowed
            if (waiting && lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED) && mayWrite()) {
                Transfer.start(this@MainActivity, now.items)
            }
        }
    }

    private fun granted(p: String) = ContextCompat.checkSelfPermission(this, p) == PackageManager.PERMISSION_GRANTED
    private fun mayWrite() = Build.VERSION.SDK_INT >= 30 || granted(Manifest.permission.WRITE_EXTERNAL_STORAGE)

    override fun offer(link: NewLink?) {
        // A .torrent file nobody added isn't needed any more.
        adding?.file?.takeIf { it != link?.file }?.let { File(it).delete() }
        adding = link
    }

    override fun add(link: NewLink, relay: Boolean, connections: Int, wifiOnly: Boolean, nightOnly: Boolean): Boolean {
        if (!Downloads.add(link, relay, connections, wifiOnly, nightOnly)) return false
        adding = null
        val missing = buildList {
            if (!mayWrite()) add(Manifest.permission.WRITE_EXTERNAL_STORAGE)
            if (Build.VERSION.SDK_INT >= 33 && !granted(Manifest.permission.POST_NOTIFICATIONS)) {
                add(Manifest.permission.POST_NOTIFICATIONS)
            }
        }
        if (missing.isNotEmpty()) ask.launch(missing.toTypedArray())
        refresh()
        return true
    }

    override fun askNotifications() {
        if (Build.VERSION.SDK_INT >= 33 && !granted(Manifest.permission.POST_NOTIFICATIONS) &&
            (shouldShowRequestPermissionRationale(Manifest.permission.POST_NOTIFICATIONS) || !asked)
        ) {
            asked = true
            ask.launch(arrayOf(Manifest.permission.POST_NOTIFICATIONS))
        } else {
            startActivity(Intent(ACTION_APP_NOTIFICATION_SETTINGS).putExtra(EXTRA_APP_PACKAGE, packageName))
        }
    }

    private var asked = false

    override fun toggle(item: Item) {
        when (item.status) {
            "done" -> open(item)
            "paused", "failed" -> Downloads.resume(item.id)
            else -> Downloads.pause(item.id)
        }
        refresh()
    }

    override fun remove(item: Item, file: Boolean) {
        Downloads.remove(item.id, file)
        refresh()
    }

    override fun limit(item: Item, bytes: Long) {
        Downloads.limit(item.id, bytes)
        refresh()
    }

    private fun start(item: Item, intent: (android.net.Uri, String) -> Intent) {
        val file = File(item.path ?: return)
        if (!file.exists()) {
            Toast.makeText(this, R.string.file_gone, Toast.LENGTH_LONG).show()
            return
        }
        if (file.isDirectory) return openFolder(file)
        val type = MimeTypeMap.getSingleton().getMimeTypeFromExtension(file.extension.lowercase()) ?: "application/octet-stream"
        try {
            val uri = FileProvider.getUriForFile(this, "$packageName.files", file)
            startActivity(intent(uri, type).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION))
        } catch (_: ActivityNotFoundException) {
            Toast.makeText(this, R.string.no_app, Toast.LENGTH_LONG).show()
        }
    }

    /** A torrent of several files: shows their folder in the phone's own file app. */
    private fun openFolder(folder: File) {
        val uri = DocumentsContract.buildDocumentUri("com.android.externalstorage.documents", "primary:Download/Prism Relay/${folder.name}")
        try {
            startActivity(Intent(Intent.ACTION_VIEW).setDataAndType(uri, DocumentsContract.Document.MIME_TYPE_DIR))
        } catch (_: ActivityNotFoundException) {
            Toast.makeText(this, getString(R.string.files_in, folder.name), Toast.LENGTH_LONG).show()
        }
    }

    override fun open(item: Item) = start(item) { uri, type -> Intent(Intent.ACTION_VIEW).setDataAndType(uri, type) }

    override fun share(item: Item) = start(item) { uri, type ->
        val send = Intent(Intent.ACTION_SEND).setType(type).putExtra(Intent.EXTRA_STREAM, uri)
        send.clipData = android.content.ClipData.newRawUri(null, uri)
        Intent.createChooser(send.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION), null)
    }
}
