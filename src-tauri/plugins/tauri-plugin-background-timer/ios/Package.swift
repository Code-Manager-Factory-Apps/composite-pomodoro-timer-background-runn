// swift-tools-version:5.5
import PackageDescription

let package = Package(
    name: "tauri-plugin-background-timer",
    platforms: [
        .iOS(.v15)
    ],
    products: [
        .library(
            name: "tauri-plugin-background-timer",
            type: .static,
            targets: ["tauri-plugin-background-timer"]
        )
    ],
    dependencies: [
        .package(name: "Tauri", path: "../.tauri/tauri-api")
    ],
    targets: [
        .target(
            name: "tauri-plugin-background-timer",
            dependencies: [
                .byName(name: "Tauri")
            ],
            path: "Sources"
        )
    ]
)
