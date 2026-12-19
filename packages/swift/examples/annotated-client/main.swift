import Foundation
let exports = try CarrotExports(executable: URL(fileURLWithPath: CommandLine.arguments[1]))
let sum = try exports.add(left: 20, right: 22)
precondition(sum == 42)
let hello = try exports.greet(name: "raíces\0🌱")
precondition(hello == "Hello, raíces\0🌱")
let r = try exports.summarize(label: "record", scores: [1,2,3], trusted: nil)
precondition(r.label == "record" && r.scores == [1,2,3] && r.trusted == nil)
do { _ = try exports.checked(value: -1); fatalError("fallible call unexpectedly succeeded") }
catch GeneratedCarrotModule.Failure.failed(3) { }
print("Generated Swift typed methods and DTOs passed")
