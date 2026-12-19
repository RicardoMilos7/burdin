package demo

import CarrotExports
import carrot.kotlin.CallException
import carrot.kotlin.Runner
import java.nio.file.Path

object GeneratedSmoke {
    @JvmStatic fun main(args: Array<String>) {
        val exports = CarrotExports(Runner(Path.of(args.single())))
        check(exports.add(9007199254740993, -2) == 9007199254740991)
        check(exports.greet("Radish λ 🥕") == "Hello, Radish λ 🥕!")
        val input = CarrotExports.Dto_ScoreInput(listOf(7, 3, 5))
        check(exports.summarize(input) == CarrotExports.Dto_ScoreReport(15, 3))
        check(exports.alias(null) == null)
        check(exports.alias("radish") == "radish")
        check(runCatching {
            exports.summarize(CarrotExports.Dto_ScoreInput(listOf(-1)))
        }.exceptionOrNull() is CallException.Remote)
        println("Generated Kotlin methods and DTOs → annotated Carrot exports passed")
    }
}
