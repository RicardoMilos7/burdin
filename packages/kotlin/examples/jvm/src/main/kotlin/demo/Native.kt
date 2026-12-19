package demo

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
            check(runCatching { it.transform(ByteArray(4097)) }.exceptionOrNull() is InvalidPayload)
        }
        session.close()
        check(runCatching { session.transform(byteArrayOf(0)) }.exceptionOrNull() is IllegalStateException)
        println("Kotlin → Carrot JNI checks passed")
    }
}
