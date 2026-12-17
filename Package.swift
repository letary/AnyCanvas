// swift-tools-version:5.9
// AnyCanvas for Apple platforms: the painter of a draw list. The manifest lives at the repo root
// because a SwiftPM target's path must be inside the package and the generated spec (spec/gen) is
// shared with every other painter. What is Apple-specific lives in painters/apple.
//
// Products:
//   AnyCanvasSpec     the generated enums of the wire format.
//   AnyCanvasPainter  the Swift draw-list reader + the CoreGraphics / CoreText painter. Swift only: the
//                     core is Rust (rust/anycanvas), linked by the host (LeCodes: inside its runtime),
//                     which hands the painter the words the core produced.
//   acpaint           (executable, macOS) a .bin draw list → PNG through the painter.
//
// The painter is CoreGraphics + CoreText only (no UIKit / AppKit), so the package builds and its tests
// run on macOS as well as iOS: `swift test` on a Mac is the fast check, the iPhone simulator through
// `xcodebuild test -scheme AnyCanvas-Package -destination 'platform=iOS Simulator,name=iPhone 17'` the real one.
import PackageDescription

let package = Package(
    name: "AnyCanvas",
    platforms: [.iOS(.v15), .macOS(.v12)],
    products: [
        .library(name: "AnyCanvasSpec", targets: ["AnyCanvasSpec"]),
        .library(name: "AnyCanvasPainter", targets: ["AnyCanvasPainter"]),
    ],
    targets: [
        // The generated enums (bun spec/generate.ts → spec/gen/Spec.swift), shared with Kotlin and TS.
        .target(
            name: "AnyCanvasSpec",
            path: "spec/gen",
            exclude: ["Spec.kt", "spec.ts"],
            sources: ["Spec.swift"]
        ),
        .target(
            name: "AnyCanvasPainter",
            dependencies: ["AnyCanvasSpec"],
            path: "painters/apple/Sources/AnyCanvasPainter",
            linkerSettings: [
                .linkedFramework("CoreGraphics"),
                .linkedFramework("CoreText"),
            ]
        ),
        // acpaint: a draw list → PNG through the painter, from the command line (macOS; the README images).
        .executableTarget(
            name: "acpaint",
            dependencies: ["AnyCanvasPainter"],
            path: "painters/apple/Sources/acpaint"
        ),
        .testTarget(
            name: "AnyCanvasTests",
            dependencies: ["AnyCanvasPainter", "AnyCanvasSpec"],
            path: "painters/apple/Tests/AnyCanvasTests"
        ),
    ]
)
