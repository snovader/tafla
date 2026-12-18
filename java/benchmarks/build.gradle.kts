import net.ltgt.gradle.errorprone.errorprone
import java.util.Locale

plugins {
    java
    alias(libs.plugins.errorprone)
    alias(libs.plugins.jmh)
    alias(libs.plugins.protobuf)
}

// SBE's code generator, which runs at build time and isn't on the benchmarks' classpath
val sbeTool = configurations.dependencyScope("sbeTool")
val sbeToolClasspath = configurations.resolvable("sbeToolClasspath") {
    extendsFrom(sbeTool.get())
}

dependencies {
    implementation(project(":core"))
    implementation(libs.agrona)
    implementation(libs.flatbuffers.java)
    implementation(libs.msgpack.core)
    implementation(libs.protobuf.java)

    "sbeTool"(libs.sbe.tool)

    testImplementation(libs.jqwik)
    testImplementation(libs.junit.jupiter)

    testRuntimeOnly(libs.junit.platform.launcher)

    errorprone(libs.errorprone.core)
    errorprone(libs.nullaway)
}

java {
    toolchain {
        languageVersion = JavaLanguageVersion.of(25)
    }
}

protobuf {
    protoc {
        artifact = libs.protoc.get().toString()
    }
}

val generateSbe = tasks.register<JavaExec>("generateSbe") {
    description = "Generates SBE's encoders and decoders for the fixed-size record and the array of structs."

    val schema = layout.projectDirectory.file("src/main/sbe/workloads.xml")
    val outputDir = layout.buildDirectory.dir("generated/sources/sbe/main/java")
    inputs.file(schema)
    outputs.dir(outputDir)

    classpath = files(sbeToolClasspath)
    mainClass = "uk.co.real_logic.sbe.SbeTool"
    args(schema.asFile.absolutePath)
    systemProperty("sbe.output.dir", outputDir.get().asFile.absolutePath)
    systemProperty("sbe.target.language", "Java")
    systemProperty("sbe.validation.stop.on.error", "true")

    doFirst {
        delete(outputDir)
    }
}

sourceSets.main {
    java.srcDir(generateSbe)
}

// The same checks as core's
tasks.withType<JavaCompile>().configureEach {
    options.release = 21
    // Error Prone reports most checks as warnings and has no flag of its own to fail on them.
    options.compilerArgs.add("-Werror")
    options.errorprone {
        error("NullAway")
        option("NullAway:OnlyNullMarked", true)
        option("NullAway:JSpecifyMode", true)
        // The generated packages hold protoc's and sbe-tool's output, and FlatBuffers classes in
        // flatc's shape. Their style is their generators', which an update can change, so they
        // aren't checked. They aren't null-marked, so NullAway skips them too.
        excludedPaths = ".*/io/github/snovader/tafla/benchmarks/generated/.*"
    }
}

tasks.named<JavaCompile>("compileJmhJava") {
    // JMH sets @Param fields and calls @Setup methods after constructing a benchmark's state
    options.errorprone {
        option("NullAway:ExcludedFieldAnnotations", "org.openjdk.jmh.annotations.Param")
        option("NullAway:CustomInitializerAnnotations", "org.openjdk.jmh.annotations.Setup")
    }
}

tasks.named<JavaCompile>("jmhCompileGeneratedClasses") {
    // JMH's generated harness, which isn't ours to change
    options.errorprone.enabled = false
}

// Agrona, whose buffers SBE's flyweights read and write, uses the JDK's internal Unsafe
val agronaJvmArgs = listOf("--add-exports=java.base/jdk.internal.misc=ALL-UNNAMED")

tasks.named<Test>("test") {
    javaLauncher = javaToolchains.launcherFor {
        languageVersion = providers.gradleProperty("testJavaVersion")
            .map { JavaLanguageVersion.of(it) }
            .orElse(JavaLanguageVersion.of(25))
    }

    useJUnitPlatform {
        includeEngines("jqwik")
    }

    jvmArgs(agronaJvmArgs)
}

// `build` compiles the benchmarks and checks JMH's annotations, without running them
tasks.named("check") {
    dependsOn(tasks.named("jmhCompileGeneratedClasses"))
}

tasks.register<JavaExec>("encodingReport") {
    description = "Prints each codec's encoded sizes, and what it does with a truncated document."
    classpath = sourceSets.main.get().runtimeClasspath
    mainClass = "io.github.snovader.tafla.benchmarks.EncodingReport"
    jvmArgs(agronaJvmArgs)
}

jmh {
    jmhVersion = libs.versions.jmh

    // Every codec of every benchmark runs in 3 forked JVMs, each of 5 warm-up and 2 measured
    // iterations of 1 s. The warm-up can't be shorter: some allocating codecs run a third faster
    // in a JVM's first seconds than from its seventh, as README.md describes. A fork's fastest
    // iteration is almost always one of its first two. `--jmhArgs` overrides these, as in
    // README.md's quick run.
    benchmarkMode = listOf("avgt")
    timeUnit = "us"
    fork = 3
    warmupIterations = 5
    warmup = "1s"
    iterations = 2
    timeOnIteration = "1s"

    // A fixed heap, so that resizing it doesn't add to some iterations. msgpack-core uses
    // sun.misc.Unsafe's memory access, which JDK 24 and later warn about.
    jvmArgs = listOf("-Xms2g", "-Xmx2g", "--sun-misc-unsafe-memory-access=allow") + agronaJvmArgs

    // JMH's GC profiler, which counts the bytes that each operation allocates from the thread's
    // allocated bytes, beside its time
    profilers = listOf("gc")

    // A benchmark whose check fails before timing, or that throws, fails the task, rather than
    // being left out of the results
    failOnError = true

    resultFormat = "JSON"
    resultsFile = layout.buildDirectory.file("results/jmh/results.json")
}

tasks.named("jmh") {
    val results = jmh.resultsFile
    doLast {
        printFastestIterations(results.get().asFile)
    }
}

/** The fastest iterations and allocations of one table's benchmarks, a row each */
class Results {
    val times = linkedMapOf<String, MutableMap<String, Double>>()
    val allocations = linkedMapOf<String, MutableMap<String, Double>>()
}

/**
 * The strategies of the nested writes, by the suffix of the names of `NestedWritesBenchmark`'s
 * methods that time them, the reference first
 */
val nestedWriteStrategies = linkedMapOf("InPlace" to "in place", "SeparateBuilders" to "separate builders")

/**
 * Prints a table of each benchmark's fastest iteration, and its ratio to tafla's, from JMH's JSON
 * results, and then a table of the bytes that each operation allocated, as the GC profiler counts
 * them: a row per benchmark and parameters other than the codec, and a column per codec. The nested
 * writes get tables of their own after those, with a column per strategy, compared with `in place`.
 */
fun printFastestIterations(results: File) {
    @Suppress("UNCHECKED_CAST")
    val runs = groovy.json.JsonSlurper().parse(results) as List<Map<String, Any>>

    val codecs = Results()
    val strategies = Results()
    var unit = ""
    for (run in runs) {
        @Suppress("UNCHECKED_CAST")
        val params = run["params"] as Map<String, String>? ?: mapOf()
        @Suppress("UNCHECKED_CAST")
        val metric = run["primaryMetric"] as Map<String, Any>
        @Suppress("UNCHECKED_CAST")
        val percentiles = metric["scorePercentiles"] as Map<String, Number>
        @Suppress("UNCHECKED_CAST")
        val secondary = run["secondaryMetrics"] as Map<String, Map<String, Any>>

        val name = run["benchmark"].toString().substringAfterLast(".jmh.")
        val strategy = nestedWriteStrategies.entries.firstOrNull { (suffix, _) ->
            name.startsWith("NestedWritesBenchmark.") && name.endsWith(suffix)
        }
        val benchmark = name.removeSuffix(strategy?.key ?: "").replace("Benchmark.", ": ")
        val others = params.filterKeys { it != "codec" }.map { (parameter, value) -> "$parameter=$value" }
        val row = (listOf(benchmark) + others).joinToString(" ")
        val column = strategy?.value ?: params.getValue("codec")
        val group = if (strategy == null) codecs else strategies

        group.times.getOrPut(row) { linkedMapOf() }[column] = percentiles.getValue("0.0").toDouble()
        unit = metric["scoreUnit"].toString()

        val allocated = secondary["gc.alloc.rate.norm"]?.get("score") as Number?
        if (allocated != null) {
            group.allocations.getOrPut(row) { linkedMapOf() }[column] = allocated.toDouble()
        }
    }

    fun time(value: Double): String = when {
        value < 0.1 -> "%.4f"
        value < 10 -> "%.3f"
        else -> "%.1f"
    }.format(Locale.ROOT, value)

    fun print(group: Results, reference: String, subject: String) {
        // A filter that leaves out the reference leaves the times without ratios
        val ratios = if (group.times.values.any { reference in it }) ", and its ratio to $reference's" else ""
        printTable("Fastest iteration$subject in $unit$ratios", group.times, reference) { value, first ->
            if (first == null) time(value) else "${time(value)} (${"%.2f".format(Locale.ROOT, value / first)}×)"
        }
        // Without ratios, which a reference of about 0 bytes makes meaningless
        if (group.allocations.isNotEmpty()) {
            val title = "Bytes allocated per operation$subject, the mean of the measured iterations"
            printTable(title, group.allocations, reference) { value, _ -> "%,.0f".format(Locale.ROOT, value) }
        }
    }

    // The codecs are compared with the first that ran, tafla unless `-p` leaves it out
    if (codecs.times.isNotEmpty()) {
        print(codecs, codecs.times.values.first().keys.first(), "")
    }
    if (strategies.times.isNotEmpty()) {
        print(strategies, nestedWriteStrategies.values.first(), " of the nested writes")
    }
}

/**
 * Prints a table of a value per benchmark and column, the reference's first, which `format`
 * formats with the reference's value of the benchmark, or null for the reference's own and for a
 * benchmark that the reference doesn't run, such as writing into reused bytes
 */
fun printTable(
    title: String,
    rows: Map<String, Map<String, Double>>,
    reference: String,
    format: (Double, Double?) -> String
) {
    val columns = rows.values.flatMap { it.keys }.distinct().sortedBy { it != reference }
    val width = rows.keys.maxOf { it.length }
    // Wide enough for the cells, and for the longer names of the nested writes' strategies
    val widths = columns.map { maxOf(16, it.length) }

    fun line(first: String, cells: List<String>): String =
        "| $first | ${cells.zip(widths).joinToString(" | ") { (cell, cellWidth) -> cell.padStart(cellWidth) }} |"

    println("\n$title\n")
    println(line("Benchmark".padEnd(width), columns))
    println(line("-".repeat(width), widths.map { "-".repeat(it - 1) + ":" }))
    for ((row, values) in rows) {
        val first = values[reference]
        val cells = columns.map { column ->
            val value = values[column] ?: return@map ""
            format(value, if (column == reference) null else first)
        }
        println(line(row.padEnd(width), cells))
    }
}
