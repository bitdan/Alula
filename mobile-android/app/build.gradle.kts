plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.compose)
}

android {
    namespace = "io.github.bitdan.alula"
    compileSdk = 37

    defaultConfig {
        // The released app is io.github.bitdan.alula, still built from mobile/. This one goes next to it.
        applicationId = "io.github.bitdan.alula.dev2"
        minSdk = 29
        targetSdk = 37
        versionCode = 1
        versionName = "0.1.0"
        // Only release builds get the key. Without it the app never looks for updates.
        buildConfigField("String", "UPDATE_PUBLIC_KEY", "\"${providers.environmentVariable("ALULA_UPDATE_PUBLIC_KEY").getOrElse("")}\"")
        val updates = providers.environmentVariable("ALULA_UPDATE_URL")
            .getOrElse("https://github.com/bitdan/Alula/releases/download/mobile-latest/mobile-update.json")
        buildConfigField("String", "UPDATE_URL", "\"$updates\"")
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
    }

    buildTypes {
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"))
        }
    }

    androidResources {
        localeFilters += listOf("en", "zh")
    }

    buildFeatures {
        compose = true
        buildConfig = true
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_11
        targetCompatibility = JavaVersion.VERSION_11
    }

    lint {
        warningsAsErrors = true
        // New versions come out all the time; that must not fail a build that did not change.
        disable += listOf("GradleDependency", "NewerVersionAvailable", "AndroidGradlePluginVersion", "OldTargetApi")
    }

    // The handshake with the fake computer runs on this computer and on a device.
    sourceSets {
        getByName("test").kotlin.directories.add("src/sharedTest/kotlin")
        getByName("androidTest").kotlin.directories.add("src/sharedTest/kotlin")
    }

    testOptions.unitTests.all {
        val link = providers.environmentVariable("ALULA_FAKE_LINK")
        it.inputs.property("link", link).optional(true)
        link.orNull?.let { value -> it.systemProperty("alula.link", value) }
    }
}

kotlin {
    compilerOptions {
        allWarningsAsErrors = true
    }
}

dependencies {
    implementation(project(":protocol"))
    implementation(project(":connection"))
    implementation(project(":sync"))
    implementation(project(":notify"))
    implementation(project(":update"))
    implementation(project(":markdown"))
    implementation(platform(libs.compose.bom))
    implementation(libs.compose.material3)
    implementation(libs.activity.compose)
    implementation(libs.okhttp)
    implementation(libs.camera.camera2)
    implementation(libs.camera.lifecycle)
    implementation(libs.camera.compose)
    implementation(libs.zxing)
    testImplementation(libs.junit)
    androidTestImplementation(libs.androidx.test.junit)
    androidTestImplementation(libs.androidx.test.runner)
}
