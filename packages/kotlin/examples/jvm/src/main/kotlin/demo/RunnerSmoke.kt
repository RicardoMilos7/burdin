package demo

import carrot.kotlin.CallException
import carrot.kotlin.Runner
import java.nio.file.Path
import kotlinx.serialization.Serializable

@Serializable data class AddArgs(val left: Long, val right: Long)
@Serializable data class BadAddArgs(val left: Long, val right: Long, val extra: Int)
@Serializable data class NameArgs(val name: String)
@Serializable data class ScoreInput(val scores: List<Long>)
@Serializable data class ScoreReport(val total: Long, val count: Long)
@Serializable data class ScoresArgs(val input: ScoreInput)
@Serializable data class AliasArgs(val name: String?)

object RunnerSmoke {
    @JvmStatic fun main(args: Array<String>) {
        val runner = Runner(Path.of(args.single()))
        check(runner.invoke<AddArgs, Long>("add", AddArgs(9007199254740993, -2)) == 9007199254740991)
        check(runner.invoke<NameArgs, String>("greet", NameArgs("Radish λ 🥕")) == "Hello, Radish λ 🥕!")
        check(runner.invoke<ScoresArgs, ScoreReport>("summarize", ScoresArgs(ScoreInput(listOf(7, 3, 5)))) == ScoreReport(15, 3))
        check(runner.invoke<ScoresArgs, ScoreReport>("summarize", ScoresArgs(ScoreInput(emptyList()))) == ScoreReport(0, 0))
        check(runner.invoke<AliasArgs, String?>("alias", AliasArgs(null)) == null)
        check(runner.invoke<AliasArgs, String?>("alias", AliasArgs("radish")) == "radish")
        check(runCatching { runner.invoke<ScoresArgs, ScoreReport>("summarize", ScoresArgs(ScoreInput(listOf(-1)))) }.exceptionOrNull() is CallException.Remote)
        check(runCatching { runner.invoke<NameArgs, Int>("not_exported", NameArgs("x")) }.exceptionOrNull() is CallException.Remote)
        check(runCatching { runner.invoke<NameArgs, String>("unknown", NameArgs("x")) }.exceptionOrNull() is CallException.Remote)
        check(runCatching { runner.invoke<NameArgs, String>("add", NameArgs("x")) }.exceptionOrNull() is CallException.Remote)
        check(runCatching { runner.invoke<BadAddArgs, Long>("add", BadAddArgs(1, 2, 3)) }.exceptionOrNull() is CallException.Remote)
        check(runCatching { runner.invoke<AddArgs, String>("add", AddArgs(2, 3)) }.exceptionOrNull() is CallException.Protocol)
        check(runCatching { runner.invoke<NameArgs, String>("bad;operation", NameArgs("x")) }.exceptionOrNull() is IllegalArgumentException)
        println("Typed Kotlin → Carrot runner checks passed")
    }
}
