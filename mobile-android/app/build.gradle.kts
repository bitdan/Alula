import com.android.build.api.artifact.SingleArtifact
import javax.inject.Inject
import org.gradle.process.ExecOperations

plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.compose)
}

// The only place for the version. The code is made of it: 1.2.3 is 1002003, as mobile-tools/release/version.ts checks.
val version = providers.fileContents(rootProject.layout.projectDirectory.file("version.txt")).asText.get().trim()
val (major, minor, patch) = version.split('.').map(String::toInt)

val updateKey = providers.environmentVariable("ALULA_UPDATE_PUBLIC_KEY").getOrElse("")
val keystore = providers.environmentVariable("ALULA_KEYSTORE_FILE").orNull

// Android refuses an update signed with another key than the installed app.
if (updateKey.isNotEmpty() && keystore == null) {
    throw GradleException("ALULA_UPDATE_PUBLIC_KEY is set, so this build would update itself. It must be signed with the release key: set ALULA_KEYSTORE_FILE and ALULA_KEYSTORE_PASSWORD.")
}

android {
    namespace = "io.github.bitdan.alula"
    compileSdk = 37

    defaultConfig {
        applicationId = "io.github.bitdan.alula"
        minSdk = 29
        targetSdk = 37
        versionCode = major * 1_000_000 + minor * 1000 + patch
        versionName = version
        manifestPlaceholders["appName"] = "Alula"
        // Only release builds get the key. Without it the app never looks for updates.
        buildConfigField("String", "UPDATE_PUBLIC_KEY", "\"$updateKey\"")
        val updates = providers.environmentVariable("ALULA_UPDATE_URL")
            .getOrElse("https://github.com/bitdan/Alula/releases/download/mobile-latest/mobile-update.json")
        buildConfigField("String", "UPDATE_URL", "\"$updates\"")
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
    }

    signingConfigs {
        if (keystore != null) {
            create("alula") {
                val password = providers.environmentVariable("ALULA_KEYSTORE_PASSWORD").orNull ?: throw GradleException("ALULA_KEYSTORE_PASSWORD is not set")
                storeFile = file(keystore)
                storePassword = password
                keyAlias = "alula"
                // PKCS12 has one password for the store and its keys.
                keyPassword = password
            }
        }
    }

    buildTypes {
        debug {
            // Goes next to the released app.
            applicationIdSuffix = if (providers.gradleProperty("quicProbe").isPresent) ".dev.quic" else ".dev"
            manifestPlaceholders["appName"] = "Alula Dev"
        }
        release {
            // Without the release key the APK is not signed.
            signingConfig = signingConfigs.findByName("alula")
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "zstd.pro")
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
        if (providers.gradleProperty("quicProbe").isPresent) {
            getByName("androidTest").jniLibs.srcDir(layout.buildDirectory.dir("quinn/jniLibs").get().asFile)
        }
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

/** Puts the debug build on the device and opens it where the user was. With `-t`, again after every change. */
@DisableCachingByDefault(because = "It changes the device.")
abstract class DevTask : DefaultTask() {
    @get:InputDirectory
    @get:PathSensitive(PathSensitivity.NONE)
    abstract val apk: DirectoryProperty

    @get:Internal
    abstract val adb: RegularFileProperty

    @get:Inject
    abstract val exec: ExecOperations

    @TaskAction
    fun run() {
        // In the background the app saves where the user is; installing ends it without asking.
        adb("shell", "input", "keyevent", "HOME")
        adb("install", "-r", apk.asFileTree.matching { include("*.apk") }.singleFile.path)
        adb("shell", "am", "start", "-n", "io.github.bitdan.alula.dev/io.github.bitdan.alula.DevActivity")
    }

    /** With more than one device, adb takes the one in ANDROID_SERIAL. */
    private fun adb(vararg args: String) {
        exec.exec { commandLine(listOf(adb.get().asFile.path) + args) }
    }
}

androidComponents {
    onVariants(selector().withBuildType("debug")) { variant ->
        tasks.register<DevTask>("dev") {
            group = "install"
            description = "Installs the debug build and opens it where the user was."
            apk = variant.artifacts.get(SingleArtifact.APK)
            adb = sdkComponents.adb
            // The device may have changed since: always install.
            outputs.upToDateWhen { false }
        }
    }
}

dependencies {
    implementation(libs.zstd.jni) {
        artifact { type = "aar" }
    }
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
