plugins { base }

tasks.register<Exec>("smoke") {
    group = "verification"
    description = "Build and run the local Carrot ↔ Kotlin/JVM Linux fixtures."
    workingDir = projectDir
    commandLine("bash", "smoke-linux.sh")
}

tasks.register<Exec>("typedSmoke") {
    group = "verification"
    description = "Run typed Kotlin interop using local kotlinx.serialization JARs."
    workingDir = projectDir
    commandLine("bash", "smoke-typed-linux.sh")
    val runner = providers.gradleProperty("carrotRunner").orNull
    if (runner != null) args(runner)
}

tasks.register<Exec>("annotatedSmoke") {
    group = "verification"
    description = "Generate and run annotation-driven Kotlin interop with local tools."
    workingDir = projectDir
    commandLine("bash", "smoke-annotated-linux.sh")
}
