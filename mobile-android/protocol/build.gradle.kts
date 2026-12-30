plugins {
    alias(libs.plugins.kotlin.jvm)
    // The computer's side of the handshake, for the tests of the other modules too.
    `java-test-fixtures`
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
    compileOnly("com.github.luben:zstd-jni:1.5.7-4")
    testImplementation("com.github.luben:zstd-jni:1.5.7-4")
    api(libs.serialization.json)
    implementation(libs.bouncycastle)
    testImplementation(libs.junit)
}

// The one place where the protocol lives. Its examples are what both apps are tested against.
val examples = rootDir.resolve("../crates/alula-remote/protocol/examples").canonicalFile

tasks.test {
    inputs.dir(examples).withPathSensitivity(PathSensitivity.RELATIVE)
    systemProperty("alula.examples", examples.path)
}
