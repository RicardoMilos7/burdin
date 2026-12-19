// swift-tools-version: 5.9
import PackageDescription

let package = Package(
    name: "CarrotBytesDemo",
    products: [.library(name: "CarrotInterop", targets: ["CarrotInterop"])],
    targets: [
        .systemLibrary(name: "CarrotBytes"),
        .target(name: "CarrotInterop", dependencies: ["CarrotBytes"]),
        .executableTarget(name: "Demo", dependencies: ["CarrotInterop"]),
        .testTarget(name: "CarrotInteropTests", dependencies: ["CarrotInterop", "CarrotBytes"]),
    ]
)
