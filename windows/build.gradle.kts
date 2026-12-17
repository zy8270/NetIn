import org.jetbrains.compose.desktop.application.dsl.TargetFormat
plugins {
    kotlin("jvm")
    id("org.jetbrains.compose")
    id("org.jetbrains.kotlin.plugin.compose")
}
kotlin { jvmToolchain(17) }
dependencies {
    implementation("org.jetbrains.compose.desktop:desktop-jvm-windows-x64:1.9.1")
    implementation(compose.material3)
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-swing:1.10.2")
    implementation("org.json:json:20250517")
}
compose.desktop {
    application {
        mainClass = "MainKt"
        nativeDistributions {
            targetFormats(TargetFormat.Msi, TargetFormat.Exe)
            packageName = "NetIn"
            packageVersion = "0.1.0"
            modules("java.net.http", "jdk.crypto.ec")
        }
    }
}

// Also supports building the Windows classpath from a Linux CI runner.
tasks.register<Sync>("portableClasspath") {
    from(configurations.runtimeClasspath)
    from(tasks.jar)
    into(layout.buildDirectory.dir("portable/lib"))
}
