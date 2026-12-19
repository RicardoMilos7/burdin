package carrot.kotlin

import java.io.IOException
import java.nio.ByteBuffer
import java.nio.charset.CodingErrorAction
import java.nio.file.Files
import java.nio.file.LinkOption.NOFOLLOW_LINKS
import java.nio.file.Path
import java.nio.file.StandardOpenOption.CREATE_NEW
import java.nio.file.StandardOpenOption.WRITE
import java.util.concurrent.TimeUnit
import kotlinx.serialization.DeserializationStrategy
import kotlinx.serialization.SerializationException
import kotlinx.serialization.SerializationStrategy
import kotlinx.serialization.json.Json
import kotlinx.serialization.serializer

private const val LIMIT = 1024 * 1024
private val methodName = Regex("[A-Za-z_][A-Za-z0-9_]{0,127}")

sealed class CallException(message: String, cause: Throwable? = null) : IOException(message, cause) {
    class Remote(val exitCode: Int) : CallException("Carrot operation exited with status $exitCode")
    class Timeout : CallException("Carrot operation exceeded its execution deadline")
    class Limit : CallException("Carrot interop payload exceeded 1 MiB")
    class Protocol(cause: Throwable? = null) : CallException("Carrot returned an invalid response", cause)
}

/** Direct client for a trusted generated Carrot executable; no shell or process discovery. */
class Runner(private val executable: Path, private val timeoutMillis: Long = 10_000) {
    init {
        require(executable.isAbsolute) { "Expected an absolute Carrot runner path" }
        require(timeoutMillis > 0) { "Expected a positive timeout" }
    }

    inline fun <reified Request, reified Response> invoke(operation: String, request: Request): Response =
        invoke(operation, request, serializer<Request>(), serializer<Response>())

    fun <Request, Response> invoke(
        operation: String,
        request: Request,
        requestSerializer: SerializationStrategy<Request>,
        responseSerializer: DeserializationStrategy<Response>,
    ): Response {
        require(methodName.matches(operation)) { "Invalid Carrot operation name" }
        val payload = Json.encodeToString(requestSerializer, request).encodeToByteArray()
        if (payload.size > LIMIT) throw CallException.Limit()
        val scratch = Files.createTempDirectory("carrot-kotlin-").toAbsolutePath()
        try {
            val requestFile = scratch.resolve("request.json")
            val reply = scratch.resolve("response.json")
            Files.write(requestFile, payload, CREATE_NEW, WRITE)
            val child = ProcessBuilder(executable.toString(), operation, requestFile.toString(), reply.toString())
                .redirectOutput(ProcessBuilder.Redirect.DISCARD)
                .redirectError(ProcessBuilder.Redirect.DISCARD)
                .start()
            try {
                child.outputStream.close()
                if (!child.waitFor(timeoutMillis, TimeUnit.MILLISECONDS)) throw CallException.Timeout()
                val code = child.exitValue()
                if (code != 0) throw CallException.Remote(code)
            } finally {
                // Java Process owns the direct child; this does not promise process-tree supervision.
                if (child.isAlive) {
                    child.destroyForcibly()
                    try {
                        child.waitFor(1, TimeUnit.SECONDS)
                    } catch (_: InterruptedException) {
                        Thread.currentThread().interrupt()
                    }
                }
            }
            if (!Files.isRegularFile(reply, NOFOLLOW_LINKS)) throw CallException.Protocol()
            if (Files.size(reply) > LIMIT) throw CallException.Limit()
            val bytes = Files.newInputStream(reply, NOFOLLOW_LINKS).use { it.readNBytes(LIMIT + 1) }
            if (bytes.size > LIMIT) throw CallException.Limit()
            if (!safeJsonDepth(bytes)) throw CallException.Protocol()
            try {
                val text = Charsets.UTF_8.newDecoder()
                    .onMalformedInput(CodingErrorAction.REPORT)
                    .onUnmappableCharacter(CodingErrorAction.REPORT)
                    .decode(ByteBuffer.wrap(bytes)).toString()
                return Json.decodeFromString(responseSerializer, text)
            } catch (failure: SerializationException) {
                throw CallException.Protocol(failure)
            } catch (failure: java.nio.charset.CharacterCodingException) {
                throw CallException.Protocol(failure)
            }
        } finally {
            // Generated runners use only these two files. No directory/symlink traversals.
            for (file in listOf(scratch.resolve("response.json"), scratch.resolve("request.json"), scratch)) {
                try { Files.deleteIfExists(file) } catch (_: IOException) { /* best-effort cleanup */ }
            }
        }
    }
}

// Preserve container nesting limits even before the serializer sees unknown fields.
private fun safeJsonDepth(bytes: ByteArray): Boolean {
    var depth = 0
    var quoted = false
    var escaped = false
    for (byte in bytes) {
        val token = byte.toInt().toChar()
        if (quoted) {
            when {
                escaped -> escaped = false
                token == '\\' -> escaped = true
                token == '"' -> quoted = false
            }
        } else {
            when (token) {
                '"' -> quoted = true
                '{', '[' -> if (++depth > 64) return false
                '}', ']' -> if (--depth < 0) return false
            }
        }
    }
    return depth == 0 && !quoted
}
