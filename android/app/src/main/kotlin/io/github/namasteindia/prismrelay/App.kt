package io.github.namasteindia.prismrelay

import android.app.Application
import android.os.Environment
import android.system.Os
import java.io.File

class App : Application() {
    override fun onCreate() {
        super.onCreate()
        // The browser's engine runs pages in processes of their own, which begin here too. The downloads have one owner.
        if (File("/proc/self/cmdline").readText().substringBefore('\u0000') != packageName) return
        @Suppress("DEPRECATION") // Files an app makes itself can be written there by path.
        val downloads = Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DOWNLOADS)
        // The torrent engine keeps what it knows of its network there; Android sets no such folder.
        Os.setenv("HOME", filesDir.path, true)
        // Copies of files given to pages before.
        File(cacheDir, "uploads").deleteRecursively()
        Native.init(this, filesDir.path, File(downloads, "Prism Relay").path)
        Prefs.load(this)
        Downloads.load()
        Notices.createChannels(this)
    }
}
