// Android application module (AGP 9 has built-in Kotlin; only the Compose compiler plugin is added).
plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.plugin.compose")
}

val appVersion = (findProperty("yk.version") as String?) ?: "1.0.0"

android {
    namespace = "studio.yukkuri"
    compileSdk {
        version = release(37) { minorApiLevel = 1 }
    }
    defaultConfig {
        applicationId = "studio.yukkuri"
        minSdk = 26
        targetSdk = 37
        versionCode = (findProperty("yk.versionCode") as String?)?.toInt() ?: 1
        versionName = appVersion
        ndk { abiFilters += listOf("arm64-v8a", "x86_64") }
    }
    signingConfigs {
        create("release") {
            // Override with -Pyk.keystore=... -Pyk.storePassword=... for store releases.
            storeFile = file((findProperty("yk.keystore") as String?) ?: "android-release.jks")
            storePassword = (findProperty("yk.storePassword") as String?) ?: "yukkuri-studio"
            keyAlias = (findProperty("yk.keyAlias") as String?) ?: "yukkuri"
            keyPassword = (findProperty("yk.keyPassword") as String?) ?: "yukkuri-studio"
        }
    }
    buildTypes {
        getByName("release") {
            isMinifyEnabled = false
            signingConfig = signingConfigs.getByName("release")
        }
    }
    buildFeatures { compose = true }
    packaging { jniLibs { useLegacyPackaging = true } }
}

dependencies {
    implementation(project(":composeApp"))
}
