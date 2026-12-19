package demo

import kotlin.system.exitProcess

fun main(args: Array<String>) {
    if (args.size != 1 || args[0].length > 8192) exitProcess(2)
    val bytes = try { args[0].hexToByteArray() } catch (_: IllegalArgumentException) { exitProcess(3) }
    println(bytes.reversedArray().toHexString())
}
