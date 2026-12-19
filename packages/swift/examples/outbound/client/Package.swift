// swift-tools-version: 5.9
import PackageDescription

let package = Package(
    name: "CarrotBytesDemo",
    targets: [
        .systemLibrary(name: "CarrotBytes"),
        .executableTarget(name: "Demo", dependencies: ["CarrotBytes"]),
    ]
)
