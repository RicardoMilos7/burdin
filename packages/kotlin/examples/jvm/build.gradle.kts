plugins { base }

tasks.register<Exec>("smoke") {
    group = "verification"
    description = "Build and run the local Carrot ↔ Kotlin/JVM Linux fixtures."
    workingDir = projectDir
    commandLine("bash", "smoke-linux.sh")
}
