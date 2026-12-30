plugins {
    alias(libs.plugins.kotlin.jvm)
}

kotlin {
    explicitApi()
    compilerOptions {
        allWarningsAsErrors = true
        jvmTarget = org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_11
    }
}

java {
    sourceCompatibility = JavaVersion.VERSION_11
    targetCompatibility = JavaVersion.VERSION_11
}

dependencies {
    api(project(":connection"))
    api(libs.coroutines.core)
    // The scripts in protocol/behavior play the whole logic together.
    testImplementation(project(":notify"))
    testImplementation(testFixtures(project(":protocol")))
    // protocol's MessageJoiner references Zstd classes when tests run on the JVM.
    testImplementation(libs.zstd.jni)
    testImplementation(libs.junit)
}

// The rules of behavior that both apps are tested against.
val behavior = rootDir.resolve("../crates/alula-remote/protocol/behavior").canonicalFile

tasks.test {
    inputs.dir(behavior).withPathSensitivity(PathSensitivity.RELATIVE)
    systemProperty("alula.behavior", behavior.path)
}
