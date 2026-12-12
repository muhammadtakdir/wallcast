plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
}

val requireReleaseSigning = System.getenv("WALLCAST_REQUIRE_RELEASE_SIGNING") == "true"

android {
    namespace = "id.wallcast.android"
    compileSdk = 35

    defaultConfig {
        applicationId = "id.wallcast.android"
        minSdk = 26
        targetSdk = 35
        versionCode = 4
        versionName = "0.5.1"

        ndk {
            abiFilters += listOf("arm64-v8a", "armeabi-v7a")
        }
    }

    signingConfigs {
        val ksPath = System.getenv("WALLCAST_KEYSTORE_PATH")
        if (!ksPath.isNullOrBlank() && file(ksPath).exists()) {
            create("release") {
                storeFile = file(ksPath)
                storePassword = System.getenv("WALLCAST_KEYSTORE_PASSWORD") ?: ""
                keyAlias = System.getenv("WALLCAST_KEY_ALIAS") ?: ""
                keyPassword = System.getenv("WALLCAST_KEY_PASSWORD") ?: ""
            }
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = false
            val releaseSigning = signingConfigs.findByName("release")
            if (requireReleaseSigning && releaseSigning == null) {
                throw GradleException(
                    "WALLCAST_REQUIRE_RELEASE_SIGNING=true tetapi keystore rilis (WALLCAST_KEYSTORE_PATH) tidak ditemukan."
                )
            }
            signingConfig = releaseSigning ?: signingConfigs.getByName("debug")
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    kotlinOptions {
        jvmTarget = "17"
    }

    packaging {
        resources {
            excludes += "/META-INF/{AL2.0,LGPL2.1}"
        }
    }
}

dependencies {
    implementation("androidx.core:core-ktx:1.15.0")
    implementation("androidx.appcompat:appcompat:1.7.0")
    implementation("com.google.android.material:material:1.12.0")
    implementation("io.github.webrtc-sdk:android:150.7871.10")
    implementation("com.squareup.okhttp3:okhttp:4.12.0")
    implementation("com.journeyapps:zxing-android-embedded:4.3.0")

    testImplementation("junit:junit:4.13.2")
    testImplementation("org.json:json:20240303")
}
