plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.plugin.compose")
}

/** The version Cargo.lock has of the Rust half; both halves must be the same. */
val verifierVersion = providers.fileContents(layout.projectDirectory.file("../../Cargo.lock")).asText.map {
    Regex("name = \"rustls-platform-verifier-android\"\\s+version = \"([^\"]+)\"").find(it)!!.groupValues[1]
}

/** One APK for each kind of processor: the engines are large. Phones are arm64-v8a, emulators x86_64 (`-Pabi=x86_64`). */
val abi = providers.gradleProperty("abi").getOrElse("arm64-v8a")

/** The app's own version, apart from the Windows app's. `-Pnumber` makes the newer one that the test updates to. */
val number = providers.gradleProperty("number").orNull ?: "1.1.0"

/** Where the app looks for updates: this repository's releases, or the test's server. */
val updates = providers.gradleProperty("updates").getOrElse("https://api.github.com/repos/NamasteIndia/prism-relay/releases?per_page=30")

android {
    namespace = "io.github.namasteindia.prismrelay"
    compileSdk { version = release(37) { minorApiLevel = 1 } }

    defaultConfig {
        applicationId = "io.github.namasteindia.prismrelay"
        minSdk = 26
        targetSdk = 36
        versionCode = number.split('.').map { it.toInt() }.let { (a, b, c) -> a * 1_000_000 + b * 1_000 + c }
        versionName = number
        buildConfigField("String", "UPDATES", "\"$updates\"")
        ndk { abiFilters += abi }
    }

    signingConfigs {
        // The owner's key, or the build machine's own (android/README.md, "Signing").
        create("app") {
            fun env(name: String) = providers.environmentVariable(name).orNull?.takeIf { it.isNotBlank() }
            storeFile = file(env("PRISM_KEYSTORE") ?: "test.keystore")
            storePassword = env("PRISM_KEYSTORE_PASSWORD") ?: "android"
            keyAlias = env("PRISM_KEY_ALIAS") ?: "test"
            keyPassword = env("PRISM_KEY_PASSWORD") ?: storePassword
            // All of them: tools that sign again, and some phones' installers, look for the old one.
            enableV1Signing = true
            enableV2Signing = true
            enableV3Signing = true
        }
    }

    buildTypes {
        release { signingConfig = signingConfigs["app"] }
    }

    buildFeatures { buildConfig = true }

    // The libraries come from `cargo ndk` and android/engine.sh (android/README.md). Packed: unpacked ones must stay aligned in the
    // APK, which many tools that sign it again break, and then it doesn't install.
    packaging { jniLibs.useLegacyPackaging = true }

    lint { checkReleaseBuilds = false }
}

dependencies {
    implementation(platform("androidx.compose:compose-bom:2026.12.00"))
    implementation("androidx.compose.material3:material3")
    implementation("androidx.activity:activity-compose:1.11.0")
    implementation("androidx.core:core-ktx:1.17.0")
    implementation("com.journeyapps:zxing-android-embedded:4.3.0")
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-android:1.10.2")
    implementation(if (abi == "x86_64") libs.geckoview.x86 else libs.geckoview.arm64)
    implementation("org.rustls:rustls-platform-verifier:${verifierVersion.get()}")
}
