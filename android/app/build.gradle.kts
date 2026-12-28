plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
}

android {
    namespace = "com.anir.linuxbox"
    compileSdk = 35

    defaultConfig {
        applicationId = "com.anir.linuxbox"
        minSdk = 26
        targetSdk = 35
        versionCode = 1
        versionName = "1.0.0"
        // الـ APK اللي بيتنزل فيه arm64 وarmv7 بس. بناء x86_64 بيحصل للمحاكي في الـ CI.
        val onlyAbi = (project.findProperty("abiFilter") as String?)
        ndk {
            abiFilters += if (onlyAbi != null) listOf(onlyAbi) else listOf("arm64-v8a")
        }
    }

    signingConfigs {
        create("release") {
            val keystorePath = System.getenv("DBX_KEYSTORE") ?: "dbx.jks"
            storeFile = file(keystorePath)
            storePassword = System.getenv("DBX_STORE_PASSWORD")
            keyAlias = System.getenv("DBX_KEY_ALIAS") ?: "debianbox"
            keyPassword = System.getenv("DBX_KEY_PASSWORD")
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = false
            signingConfig = signingConfigs.getByName("release")
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    kotlinOptions { jvmTarget = "17" }

    // مكتبات Rust بتتحط هنا كملفات so عشان أندرويد يسمح بتشغيلها.
    sourceSets["main"].jniLibs.srcDirs("src/main/jniLibs")

    // المكتبة الأصلية بتتضغط جوه الـ APK، فالحجم اللي بينزل للمستخدم بيقل.
    packaging {
        jniLibs {
            useLegacyPackaging = true
        }
    }
}

dependencies {
    implementation("androidx.core:core-ktx:1.13.1")
    implementation("androidx.activity:activity-ktx:1.9.3")
    // شيزوكو: صلاحية شل من غير روت. الدوال بتتنادى من Rust عن طريق ShizukuBridge.
    implementation("dev.rikka.shizuku:api:13.1.5")
    implementation("dev.rikka.shizuku:provider:13.1.5")
}
