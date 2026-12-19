package demo

import java.nio.file.Files
import java.nio.file.Path
import java.nio.file.StandardOpenOption.CREATE_NEW
import java.nio.file.StandardOpenOption.WRITE
import kotlin.system.exitProcess

private const val LIMIT = 1024 * 1024

private object WorkerFixture

fun main(args: Array<String>) {
    if (args.size != 2) exitProcess(2)
    val response = Path.of(args[1])
    val mode = Path.of(WorkerFixture::class.java.protectionDomain.codeSource.location.toURI()).fileName.toString()
    when (mode) {
        "empty success.jar" -> return
        "directory.jar" -> { Files.createDirectory(response); return }
        "symlink.jar" -> { Files.createSymbolicLink(response, Path.of(args[0])); return }
        "oversized.jar" -> { Files.write(response, ByteArray(LIMIT + 1), CREATE_NEW, WRITE); return }
        "failure.jar" -> { Files.write(response, byteArrayOf(123), CREATE_NEW, WRITE); exitProcess(37) }
        "slow.jar" -> Thread.sleep(2000)
    }
    val bytes = Files.newInputStream(Path.of(args[0])).use { it.readNBytes(LIMIT + 1) }
    if (bytes.size > LIMIT) exitProcess(3)
    Files.write(response, bytes.reversedArray(), CREATE_NEW, WRITE)
}
