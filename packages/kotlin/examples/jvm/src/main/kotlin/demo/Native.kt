package demo

import java.util.concurrent.CountDownLatch
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit

private const val MAX_PAYLOAD = 1024 * 1024

class InvalidPayload(message: String) : IllegalArgumentException(message)

private object Native {
    @JvmStatic external fun open(key: Int): Long
    @JvmStatic external fun transform(handle: Long, bytes: ByteArray): ByteArray
    @JvmStatic external fun close(handle: Long)
}

class Session(key: Int) : AutoCloseable {
    private var handle: Long
    init {
        require(key in 0..255)
        handle = Native.open(key)
    }

    @Synchronized fun transform(bytes: ByteArray): ByteArray {
        check(handle != 0L) { "Session is closed" }
        return Native.transform(handle, bytes)
    }

    @Synchronized override fun close() {
        val old = handle
        handle = 0
        if (old != 0L) Native.close(old)
    }
}

object NativeSmoke {
    @JvmStatic fun main(args: Array<String>) {
        System.load(args.single())
        val session = Session(0x55)
        session.use {
            val input = byteArrayOf(0, -1, 0x55)
            check(it.transform(input).contentEquals(byteArrayOf(0x55, -86, 0)))
            check(input.contentEquals(byteArrayOf(0, -1, 0x55)))
            val bulk = ByteArray(MAX_PAYLOAD) { index -> (index % 251).toByte() }
            val transformed = it.transform(bulk)
            check(transformed.size == bulk.size)
            check(bulk.indices.all { i -> transformed[i] == ((i % 251) xor 0x55).toByte() })
            check(bulk.indices.all { i -> bulk[i] == (i % 251).toByte() })
            check(it.transform(ByteArray(0)).isEmpty())
            check(runCatching { it.transform(ByteArray(MAX_PAYLOAD + 1)) }.exceptionOrNull() is InvalidPayload)
            check(it.transform(byteArrayOf(0x55)).contentEquals(byteArrayOf(0)))
        }
        session.close()
        check(runCatching { session.transform(byteArrayOf(0)) }.exceptionOrNull() is IllegalStateException)
        check(runCatching { Session(256) }.exceptionOrNull() is IllegalArgumentException)
        testConcurrentCallsAndClose()
        println("Kotlin → Carrot JNI checks passed")
    }
}

private fun testConcurrentCallsAndClose() {
    val threads = Executors.newFixedThreadPool(5)
    try {
        Session(42).use { shared ->
            val calls = (0 until 4).map { worker ->
                threads.submit {
                    Session(worker).use { separate ->
                        val input = byteArrayOf(worker.toByte(), -1)
                        repeat(250) {
                            check(shared.transform(input).contentEquals(byteArrayOf((worker xor 42).toByte(), (-1 xor 42).toByte())))
                            check(separate.transform(input).contentEquals(byteArrayOf(0, (-1 xor worker).toByte())))
                        }
                    }
                }
            }
            calls.forEach { it.get(10, TimeUnit.SECONDS) }

            val ready = CountDownLatch(5)
            val start = CountDownLatch(1)
            val racers = (0 until 4).map {
                threads.submit {
                    ready.countDown()
                    check(start.await(10, TimeUnit.SECONDS))
                    repeat(250) {
                        val result = runCatching { shared.transform(byteArrayOf(42)) }
                        if (result.isSuccess) {
                            check(result.getOrThrow().contentEquals(byteArrayOf(0)))
                        } else {
                            check(result.exceptionOrNull() is IllegalStateException)
                        }
                    }
                }
            }
            val closer = threads.submit {
                ready.countDown()
                check(start.await(10, TimeUnit.SECONDS))
                repeat(100) { shared.close() }
            }
            check(ready.await(10, TimeUnit.SECONDS))
            start.countDown()
            closer.get(10, TimeUnit.SECONDS)
            racers.forEach { it.get(10, TimeUnit.SECONDS) }
            check(runCatching { shared.transform(byteArrayOf(42)) }.exceptionOrNull() is IllegalStateException)
        }
    } finally {
        threads.shutdownNow()
        check(threads.awaitTermination(10, TimeUnit.SECONDS))
    }
}
