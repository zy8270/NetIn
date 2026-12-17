plugins {
    id("com.android.application")
    kotlin("android")
    id("org.jetbrains.kotlin.plugin.compose")
}
val netinAbi = providers.gradleProperty("netinAbi").getOrElse("arm64-v8a")
android {
    namespace = "io.netin.host"
    compileSdk = 36
    buildToolsVersion = "36.0.0"
    ndkVersion = "27.2.12479018"
    defaultConfig {
        applicationId = "io.netin.host"
        ndk { abiFilters += netinAbi }
        minSdk = 28
        targetSdk = 36
        versionCode = 1
        versionName = "0.1.0-dev"
    }
    buildFeatures { compose = true }
    sourceSets["main"].jniLibs.srcDir("build/native")
    sourceSets["main"].assets.srcDir(rootProject.file("notices"))
    packaging { jniLibs { useLegacyPackaging = true } }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}
kotlin { jvmToolchain(17) }
dependencies {
    implementation("com.squareup.okhttp3:okhttp:4.12.0")
    implementation("androidx.documentfile:documentfile:1.1.0")
    implementation("androidx.activity:activity-compose:1.11.0")
    implementation(platform("androidx.compose:compose-bom:2025.10.00"))
    implementation("androidx.compose.material3:material3")
    implementation("androidx.compose.material:material-icons-core")
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-android:1.10.2")
}

val checkNative by tasks.registering {
    val nativeDir = layout.buildDirectory.dir("native/$netinAbi")
    doLast {
        listOf("netin","frpc","ngrok","cloudflared").forEach { name ->
            check(nativeDir.get().file("lib$name.so").asFile.isFile) {
                "Missing lib$name.so. Run scripts/providers.sh $netinAbi and scripts/native.sh $netinAbi first."
            }
        }
    }
}
tasks.named("preBuild") { dependsOn(checkNative) }
