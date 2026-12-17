plugins {
    id("com.android.application")
    kotlin("android")
    id("org.jetbrains.kotlin.plugin.compose")
}
val netinAbi = providers.gradleProperty("netinAbi").getOrElse("arm64-v8a")
val supportedAbis = setOf("armeabi-v7a", "arm64-v8a", "x86", "x86_64")
val selectedAbis = if (netinAbi == "universal") supportedAbis else setOf(netinAbi)
require(supportedAbis.containsAll(selectedAbis)) { "Unknown netinAbi: $netinAbi" }
android {
    namespace = "io.netin.host"
    compileSdk = 36
    buildToolsVersion = "36.0.0"
    ndkVersion = "27.2.12479018"
    defaultConfig {
        applicationId = "io.netin.host"
        ndk { abiFilters.addAll(selectedAbis) }
        minSdk = 24
        targetSdk = 36
        versionCode = 2
        versionName = "0.1.1-dev"
        if (providers.gradleProperty("netinPreview").isPresent) applicationIdSuffix = ".preview"
        manifestPlaceholders["appTitle"] = if (providers.gradleProperty("netinPreview").isPresent) "NetIn 测试" else "NetIn"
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
    implementation("androidx.webkit:webkit:1.12.1")
    implementation("androidx.documentfile:documentfile:1.1.0")
    implementation("androidx.activity:activity-compose:1.11.0")
    implementation(platform("androidx.compose:compose-bom:2025.10.00"))
    implementation("androidx.compose.material3:material3")
    implementation("androidx.compose.material:material-icons-core")
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-android:1.10.2")
}

val checkNative by tasks.registering {
    val nativeDir = layout.buildDirectory.dir("native")
    doLast {
        for (abi in selectedAbis) {
            for (name in listOf("netin", "frpc", "ngrok", "cloudflared")) {
                check(nativeDir.get().file("$abi/lib$name.so").asFile.isFile) {
                    "Missing $abi/lib$name.so. Run scripts/providers.sh $abi and scripts/native.sh $abi first."
                }
            }
        }
    }
}
tasks.named("preBuild") { dependsOn(checkNative) }
