package io.github.namasteindia.prismrelay

import android.content.Context

/** The Rust side (`crates/prism-android`). */
object Native {
    init {
        System.loadLibrary("prism_android")
    }

    @JvmStatic
    external fun init(context: Context, data: String, downloads: String)

    /** One request and its answer, both JSON. `check` and `hold` take time: never on the main thread. */
    @JvmStatic
    external fun call(request: String): String
}
