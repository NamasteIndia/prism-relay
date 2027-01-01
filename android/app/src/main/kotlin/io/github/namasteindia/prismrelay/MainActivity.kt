package io.github.namasteindia.prismrelay

import android.Manifest
import android.content.ActivityNotFoundException
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import android.os.Bundle
import android.provider.Settings.ACTION_APP_NOTIFICATION_SETTINGS
import android.provider.Settings.EXTRA_APP_PACKAGE
import android.view.ViewGroup
import android.webkit.MimeTypeMap
import android.widget.FrameLayout
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.compose.BackHandler
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.content.ContextCompat
import androidx.core.content.FileProvider
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.lifecycleScope
import androidx.lifecycle.repeatOnLifecycle
import java.io.File
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** Points of the speed graph, one every half second. */
const val SPEEDS = 60

class MainActivity : ComponentActivity(), Actions {
    private var state by mutableStateOf(State())
    private var speeds by mutableStateOf<Map<String, List<Long>>>(emptyMap())
    private var tab by mutableIntStateOf(DOWNLOADS)

    /** The link in the New download sheet; null while it is closed. */
    private var adding by mutableStateOf<NewLink?>(null)
    private val browser by lazy { Browser(this, lifecycleScope, ::offer) }

    /** Refused permissions are no reason to stop: downloads run without a visible notification too. */
    private val ask = registerForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) { refresh() }
    private val pick = registerForActivityResult(ActivityResultContracts.StartActivityForResult()) {
        browser.filePicked(it.resultCode, it.data)
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        adding = savedInstanceState?.getString("adding")?.let { NewLink(it) }
        tab = savedInstanceState?.getInt("tab") ?: DOWNLOADS
        if (savedInstanceState == null) take(intent)
        browser.pickFile = { runCatching { pick.launch(it) }.isSuccess }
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

    /** A video of the browser over everything. */
    @Composable
    private fun Fullscreen() {
        val view = browser.fullscreen ?: return
        BackHandler { browser.leaveFullscreen() }
        DisposableEffect(view) {
            val bars = WindowCompat.getInsetsController(window, window.decorView)
            bars.systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
            bars.hide(WindowInsetsCompat.Type.systemBars())
            onDispose { bars.show(WindowInsetsCompat.Type.systemBars()) }
        }
        AndroidView({ FrameLayout(it) }, Modifier.fillMaxSize().background(Color.Black)) { frame ->
            if (frame.getChildAt(0) !== view) {
                frame.removeAllViews()
                (view.parent as? ViewGroup)?.removeView(view)
                frame.addView(view, FrameLayout.LayoutParams(-1, -1))
            }
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        take(intent)
    }

    override fun onSaveInstanceState(outState: Bundle) {
        super.onSaveInstanceState(outState)
        outState.putString("adding", adding?.url)
        outState.putInt("tab", tab)
    }

    override fun onStart() {
        super.onStart()
        browser.current?.web?.onResume()
    }

    override fun onStop() {
        super.onStop()
        browser.current?.web?.onPause()
    }

    override fun onDestroy() {
        browser.closeAll()
        super.onDestroy()
    }

    private fun take(intent: Intent) {
        if (intent.action == Intent.ACTION_SEND) {
            val text = intent.getStringExtra(Intent.EXTRA_TEXT).orEmpty()
            // Someone who shares a link knows what they want: the tutorial comes after it.
            offer(NewLink(linkIn(text) ?: text))
        }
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
            val waiting = now.items.any { it.active } && !now.allowed
            if (waiting && lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED) && mayWrite()) {
                Transfer.start(this@MainActivity, now.items)
            }
        }
    }

    private fun granted(p: String) = ContextCompat.checkSelfPermission(this, p) == PackageManager.PERMISSION_GRANTED
    private fun mayWrite() = Build.VERSION.SDK_INT >= 30 || granted(Manifest.permission.WRITE_EXTERNAL_STORAGE)

    override fun offer(link: NewLink?) {
        adding = link
    }

    override fun add(link: NewLink, relay: Boolean, connections: Int, wifiOnly: Boolean): Boolean {
        if (!Downloads.add(link, relay, connections, wifiOnly)) return false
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
        val type = MimeTypeMap.getSingleton().getMimeTypeFromExtension(file.extension.lowercase()) ?: "application/octet-stream"
        try {
            val uri = FileProvider.getUriForFile(this, "$packageName.files", file)
            startActivity(intent(uri, type).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION))
        } catch (_: ActivityNotFoundException) {
            Toast.makeText(this, R.string.no_app, Toast.LENGTH_LONG).show()
        }
    }

    override fun open(item: Item) = start(item) { uri, type -> Intent(Intent.ACTION_VIEW).setDataAndType(uri, type) }

    override fun share(item: Item) = start(item) { uri, type ->
        val send = Intent(Intent.ACTION_SEND).setType(type).putExtra(Intent.EXTRA_STREAM, uri)
        send.clipData = android.content.ClipData.newRawUri(null, uri)
        Intent.createChooser(send.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION), null)
    }
}
