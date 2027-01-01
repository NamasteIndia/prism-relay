pluginManagement {
    repositories {
        google()
        mavenCentral()
        gradlePluginPortal()
    }
}
dependencyResolutionManagement {
    repositoriesMode = RepositoriesMode.FAIL_ON_PROJECT_REPOS
    repositories {
        google()
        mavenCentral()
        // GeckoView, the browser's engine.
        maven("https://maven.mozilla.org/maven2/") {
            content { includeGroup("org.mozilla.geckoview") }
        }
        // The Kotlin half of rustls-platform-verifier, which checks certificates with Android.
        maven("https://github.com/rustls/rustls-platform-verifier/raw/maven-archive/android-release-support/maven/") {
            content { includeModule("org.rustls", "rustls-platform-verifier") }
        }
    }
}
rootProject.name = "prism-relay-android"
include(":app")
