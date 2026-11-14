// AGP 9 brings its own Kotlin (built-in Kotlin); this pins the Kotlin Gradle plugin
// to the catalog version instead of the one AGP bundles.
buildscript {
    repositories {
        google()
        mavenCentral()
    }
    dependencies {
        classpath(libs.kotlin.gradle.plugin)
    }
}

plugins {
    alias(libs.plugins.android.application) apply false
}
