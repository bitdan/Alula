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
    testImplementation(libs.junit)
    testImplementation(libs.serialization.json)
}

// The rules of behavior that both apps are tested against.
val behavior = rootDir.resolve("../crates/alula-remote/protocol/behavior").canonicalFile

tasks.test {
    inputs.dir(behavior).withPathSensitivity(PathSensitivity.RELATIVE)
    systemProperty("alula.behavior", behavior.path)
}
