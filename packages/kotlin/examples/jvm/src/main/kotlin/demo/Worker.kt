package demo

import java.nio.file.Files
import java.nio.file.Path
import java.nio.file.StandardOpenOption.CREATE_NEW
import java.nio.file.StandardOpenOption.WRITE
import kotlin.system.exitProcess

private const val LIMIT = 1024 * 1024

fun main(args: Array<String>) {
    if (args.size != 2) exitProcess(2)
    val bytes = Files.newInputStream(Path.of(args[0])).use { it.readNBytes(LIMIT + 1) }
    if (bytes.size > LIMIT) exitProcess(3)
    Files.write(Path.of(args[1]), bytes.reversedArray(), CREATE_NEW, WRITE)
}
