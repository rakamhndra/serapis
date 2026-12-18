plugins {
    id("com.android.application") version "8.7.3"
    id("org.jetbrains.kotlin.android") version "2.0.21"
}

val fixtureId = providers.gradleProperty("fixtureId").orElse("dev.serapis.fixture.two")

android {
    namespace = "dev.serapis.fixture"
    compileSdk = 35

    defaultConfig {
        applicationId = fixtureId.get()
        minSdk = 35
        targetSdk = 35
        versionCode = 1
        versionName = "0.1.0"
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    kotlinOptions {
        jvmTarget = "17"
    }
}
