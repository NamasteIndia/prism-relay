package io.github.namasteindia.prismrelay

import android.app.Application
import android.os.Environment
import java.io.File

class App : Application() {
    override fun onCreate() {
        super.onCreate()
        @Suppress("DEPRECATION") // Files an app makes itself can be written there by path.
        val downloads = Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DOWNLOADS)
        Native.init(this, filesDir.path, File(downloads, "Prism Relay").path)
        Prefs.load(this)
        Downloads.load()
        Notices.createChannels(this)
    }
}
