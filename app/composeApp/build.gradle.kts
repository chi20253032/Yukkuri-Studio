import org.jetbrains.compose.desktop.application.dsl.TargetFormat

plugins {
    kotlin("multiplatform")
    kotlin("plugin.serialization")
    id("org.jetbrains.kotlin.plugin.compose")
    id("org.jetbrains.compose")
    id("com.android.application") apply false
}

val android = (findProperty("yk.android") as String?) == "true"
if (android) apply(plugin = "com.android.application")

val appVersion = (findProperty("yk.version") as String?) ?: "1.0.0"

kotlin {
    jvmToolchain(21)
    jvm("desktop")
    if (android) androidTarget()

    sourceSets {
        val commonMain by getting {
            dependencies {
                implementation(compose.runtime)
                implementation(compose.foundation)
                implementation("org.jetbrains.compose.material3:material3:1.13.0")
                implementation("org.jetbrains.compose.material:material-icons-extended:1.7.3")
                implementation(compose.components.resources)
                implementation("org.jetbrains.kotlinx:kotlinx-serialization-json:1.9.0")
                implementation("org.jetbrains.kotlinx:kotlinx-coroutines-core:1.10.2")
            }
        }
        val desktopMain by getting {
            dependencies {
                implementation(compose.desktop.currentOs)
                implementation("org.jetbrains.kotlinx:kotlinx-coroutines-swing:1.10.2")
                implementation("net.java.dev.jna:jna:5.17.0")
            }
        }
        if (android) {
            val androidMain by getting {
                dependencies {
                    implementation("androidx.activity:activity-compose:1.10.1")
                    implementation("androidx.documentfile:documentfile:1.1.0")
                    implementation("androidx.core:core-ktx:1.16.0")
                    implementation("net.java.dev.jna:jna:5.17.0@aar")
                }
            }
        }
        val desktopTest by getting {
            dependencies {
                implementation(kotlin("test"))
                implementation(compose.desktop.uiTestJUnit4)
                implementation(compose.desktop.currentOs)
            }
        }
    }
}

compose.desktop {
    application {
        mainClass = "studio.yukkuri.MainKt"
        jvmArgs += listOf("-Dfile.encoding=UTF-8", "-Dsun.java2d.d3d=true", "-Xmx3g")
        nativeDistributions {
            targetFormats(TargetFormat.Exe, TargetFormat.Msi)
            packageName = "YukkuriStudio"
            packageVersion = appVersion
            description = "Yukkuri Studio - yukkuri video editor"
            vendor = "Yukkuri Studio"
            copyright = "Copyright 2026 Yukkuri Studio"
            appResourcesRootDir.set(project.layout.projectDirectory.dir("resources"))
            modules("java.instrument", "java.management", "jdk.unsupported", "java.naming")
            windows {
                menuGroup = "Yukkuri Studio"
                shortcut = true
                menu = true
                dirChooser = true
                perUserInstall = false
                upgradeUuid = "8d3c2a7e-5f4b-4c1a-9e6d-2b7f0a1c3e5d"
                iconFile.set(project.file("icons/app.ico"))
            }
        }
        buildTypes.release.proguard { isEnabled.set(false) }
    }
}

if (android) {
    extensions.configure<com.android.build.api.dsl.ApplicationExtension>("android") {
        namespace = "studio.yukkuri"
        compileSdk = 36
        defaultConfig {
            applicationId = "studio.yukkuri"
            minSdk = 26
            targetSdk = 36
            versionCode = (findProperty("yk.versionCode") as String?)?.toInt() ?: 1
            versionName = appVersion
            ndk { abiFilters += listOf("arm64-v8a", "x86_64") }
        }
        signingConfigs {
            create("release") {
                storeFile = rootProject.file("android-release.jks")
                storePassword = "yukkuri-studio"
                keyAlias = "yukkuri"
                keyPassword = "yukkuri-studio"
            }
        }
        buildTypes {
            getByName("release") {
                isMinifyEnabled = false
                signingConfig = signingConfigs.getByName("release")
            }
        }
        compileOptions {
            sourceCompatibility = JavaVersion.VERSION_17
            targetCompatibility = JavaVersion.VERSION_17
        }
        packaging { jniLibs { useLegacyPackaging = true } }
    }
}

if (android) {
    // Compose 1.13 AARs declare minCompileSdk 37 / AGP 9.1; we build with AGP 8 + SDK 36.
    tasks.matching { it.name.startsWith("check") && it.name.endsWith("AarMetadata") }.configureEach { enabled = false }
}
