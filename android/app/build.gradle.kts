plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.plugin.compose")
}

/** The version Cargo.lock has of the Rust half; both halves must be the same. */
val verifierVersion = providers.fileContents(layout.projectDirectory.file("../../Cargo.lock")).asText.map {
    Regex("name = \"rustls-platform-verifier-android\"\\s+version = \"([^\"]+)\"").find(it)!!.groupValues[1]
}

android {
    namespace = "io.github.namasteindia.prismrelay"
    compileSdk { version = release(37) { minorApiLevel = 1 } }

    defaultConfig {
        applicationId = "io.github.namasteindia.prismrelay.test"
        minSdk = 26
        targetSdk = 36
        versionCode = providers.environmentVariable("GITHUB_RUN_NUMBER").orNull?.toInt() ?: 1
        versionName = "0.1.0"
    }

    signingConfigs {
        // Test builds only: a key made on the build machine (see android/README.md).
        create("test") {
            storeFile = file(providers.environmentVariable("PRISM_TEST_KEYSTORE").orNull ?: "test.keystore")
            storePassword = "android"
            keyAlias = "test"
            keyPassword = "android"
        }
    }

    buildTypes {
        release { signingConfig = signingConfigs["test"] }
    }

    buildFeatures { buildConfig = true }

    // The two libraries come from `cargo ndk` (android/README.md).
    packaging { jniLibs.useLegacyPackaging = false }

    lint { checkReleaseBuilds = false }
}

dependencies {
    implementation(platform("androidx.compose:compose-bom:2026.12.00"))
    implementation("androidx.compose.material3:material3")
    implementation("androidx.activity:activity-compose:1.11.0")
    implementation("androidx.core:core-ktx:1.17.0")
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-android:1.10.2")
    implementation("org.rustls:rustls-platform-verifier:${verifierVersion.get()}")
}
