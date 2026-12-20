// swift-tools-version: 5.9
import PackageDescription

let package = Package(
    name: "__MODULE__",
    platforms: [.iOS(.v15), .macOS(.v12), .tvOS(.v15), .watchOS("26.0")],
    products: [.library(name: "__MODULE__", type: .static, targets: ["__MODULE__"])],
    targets: [.target(name: "__MODULE__", path: "Sources")]
)
