// The AnyCanvas Android library: the Kotlin painter over android.graphics + the JNI declarations of the
// SVG binding (Svg.kt). Pure Kotlin: the natives (src/main/cpp/anycanvas_jni.cpp) are compiled into the
// host's own native library, which links the Rust core. Inside a Gradle build:
// `include(":anycanvas"); project(":anycanvas").projectDir = file("<AnyCanvas>/painters/android/anycanvas")`.
plugins {
    id("com.android.library")
    id("org.jetbrains.kotlin.android")
}

android {
    namespace = "io.letary.anycanvas"
    compileSdk = 36

    defaultConfig {
        minSdk = 23
    }

    sourceSets {
        getByName("main") {
            // The generated spec enums are shared with every language: Kotlin reads them from spec/gen.
            kotlin.srcDir("../../../spec/gen")
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}

kotlin {
    compilerOptions { jvmTarget.set(org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_17) }
}
