package demo

import java.nio.file.Files
import java.nio.file.Path
import java.nio.file.StandardOpenOption.CREATE_NEW
import java.nio.file.StandardOpenOption.WRITE
import kotlinx.serialization.Serializable
import kotlinx.serialization.decodeFromString
import kotlinx.serialization.encodeToString
import kotlinx.serialization.json.Json
import kotlin.system.exitProcess

@Serializable data class Numbers(val values: List<Long>)
@Serializable data class Greeting(val name: String, val excited: Boolean)
@Serializable data class Profile(val name: String, val scores: List<Long>, val active: Boolean, val alias: String?)
@Serializable data class ProfileSummary(val label: String, val total: Long, val scores: List<Long>, val alias: String?)

fun main(args: Array<String>) {
    if (args.size != 3) exitProcess(2)
    val raw = Files.newInputStream(Path.of(args[1])).use { it.readNBytes(1024 * 1024 + 1) }
    if (raw.size > 1024 * 1024) exitProcess(3)
    val text = raw.decodeToString(throwOnInvalidSequence = true)
    val response = try {
        when (args[0]) {
            "sum" -> Json.encodeToString(Json.decodeFromString<Numbers>(text).values.fold(0L, Math::addExact))
            "greet" -> {
                val greeting = Json.decodeFromString<Greeting>(text)
                Json.encodeToString("Hello, " + greeting.name + if (greeting.excited) "!" else ".")
            }
            "summarize" -> {
                val profile = Json.decodeFromString<Profile>(text)
                Json.encodeToString(ProfileSummary(
                    if (profile.active) "active:" + profile.name else "inactive:" + profile.name,
                    profile.scores.fold(0L, Math::addExact), profile.scores.sorted(), profile.alias,
                ))
            }
            "wrong_type" -> Json.encodeToString("not a number")
            else -> exitProcess(41)
        }
    } catch (_: IllegalArgumentException) {
        exitProcess(42)
    } catch (_: ArithmeticException) {
        exitProcess(43)
    }
    Files.writeString(Path.of(args[2]), response, CREATE_NEW, WRITE)
}
