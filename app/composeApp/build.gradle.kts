import org.jetbrains.compose.desktop.application.dsl.TargetFormat

plugins {
    kotlin("multiplatform")
    kotlin("plugin.serialization")
    id("org.jetbrains.kotlin.plugin.compose")
    id("org.jetbrains.compose")
    id("com.android.kotlin.multiplatform.library")
}

val appVersion = (findProperty("yk.version") as String?) ?: "1.0.0"

kotlin {
    jvmToolchain(21)
    jvm("desktop")
    android {
        namespace = "studio.yukkuri.shared"
        compileSdk {
            version = release(37) { minorApiLevel = 1 }
        }
        minSdk = 26
    }

    sourceSets {
        val commonMain by getting {
            dependencies {
                api(compose.runtime)
                api(compose.foundation)
                api("org.jetbrains.compose.material3:material3:1.13.0")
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
        val androidMain by getting {
            dependencies {
                api("androidx.activity:activity-compose:1.10.1")
                implementation("androidx.documentfile:documentfile:1.1.0")
                implementation("androidx.core:core-ktx:1.16.0")
                implementation("net.java.dev.jna:jna:5.17.0@aar")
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

