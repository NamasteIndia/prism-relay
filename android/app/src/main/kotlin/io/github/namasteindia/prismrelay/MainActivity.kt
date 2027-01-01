package io.github.namasteindia.prismrelay

import android.Manifest
import android.content.ActivityNotFoundException
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import android.os.Bundle
import android.webkit.MimeTypeMap
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.core.content.ContextCompat
import androidx.core.content.FileProvider
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.lifecycleScope
import androidx.lifecycle.repeatOnLifecycle
import java.io.File
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

class MainActivity : ComponentActivity() {
    private var state by mutableStateOf(State())

    /** The link in the New download sheet; null while it is closed. */
    private var adding by mutableStateOf<String?>(null)

    /** Refused permissions are no reason to stop: downloads run without a visible notification too. */
    private val ask = registerForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) { refresh() }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        adding = savedInstanceState?.getString("adding")
        if (savedInstanceState == null) take(intent)
        setContent {
            PrismTheme {
                AppScreen(
                    state = state,
                    adding = adding,
                    onAdding = { adding = it },
                    onAdd = ::add,
                    onPause = { Downloads.pause(it.id); refresh() },
                    onResume = { Downloads.resume(it.id); refresh() },
                    onRemove = { item, file -> Downloads.remove(item.id, file); refresh() },
                    onOpen = ::open,
                )
            }
        }
        lifecycleScope.launch {
            repeatOnLifecycle(Lifecycle.State.STARTED) {
                while (true) {
                    refresh()
                    delay(500)
                }
            }
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        take(intent)
    }

    override fun onSaveInstanceState(outState: Bundle) {
        super.onSaveInstanceState(outState)
        outState.putString("adding", adding)
    }

    private fun take(intent: Intent) {
        if (intent.action == Intent.ACTION_SEND) {
            val text = intent.getStringExtra(Intent.EXTRA_TEXT).orEmpty()
            adding = linkIn(text) ?: text
        }
    }

    private fun refresh() {
        lifecycleScope.launch {
            val now = withContext(Dispatchers.IO) { Downloads.state() }
            state = now
            val waiting = now.items.any { it.active } && !now.allowed
            if (waiting && lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED) && mayWrite()) {
                Transfer.start(this@MainActivity)
            }
        }
    }

    private fun granted(p: String) = ContextCompat.checkSelfPermission(this, p) == PackageManager.PERMISSION_GRANTED
    private fun mayWrite() = Build.VERSION.SDK_INT >= 30 || granted(Manifest.permission.WRITE_EXTERNAL_STORAGE)

    private fun add(url: String): Boolean {
        if (!Downloads.add(url)) return false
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

    private fun open(item: Item) {
        val file = File(item.path ?: return)
        val type = MimeTypeMap.getSingleton().getMimeTypeFromExtension(file.extension.lowercase())
        try {
            val uri = FileProvider.getUriForFile(this, "$packageName.files", file)
            startActivity(
                Intent(Intent.ACTION_VIEW)
                    .setDataAndType(uri, type ?: "application/octet-stream")
                    .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION),
            )
        } catch (_: ActivityNotFoundException) {
            Toast.makeText(this, R.string.no_app, Toast.LENGTH_LONG).show()
        }
    }
}
