// The golden draw lists (tests/golden/expected: the core's .bin and its .json dump) as the Swift tests
// see them. The core itself is tested in Rust; here the lists are the painter's input.
//
// The corpus is read from the repo through #filePath: that works for `swift test` on the Mac and for
// the iPhone simulator (which sees the Mac's filesystem).
import Foundation
import XCTest
import AnyCanvasPainter
import AnyCanvasSpec

enum Golden {
    static let repoRoot: URL = {
        var u = URL(fileURLWithPath: #filePath)
        for _ in 0..<5 { u.deleteLastPathComponent() }   // Golden.swift → AnyCanvasTests → Tests → apple → painters → repo
        return u
    }()
    static let dir = repoRoot.appendingPathComponent("tests/golden")
    static let outDir = repoRoot.appendingPathComponent("tests/out/apple")

    static func names() throws -> [String] {
        try FileManager.default.contentsOfDirectory(atPath: dir.appendingPathComponent("expected").path)
            .filter { $0.hasSuffix(".bin") }.map { String($0.dropLast(4)) }.sorted()
    }

    static func expectedJson(_ name: String) throws -> String {
        try String(contentsOf: dir.appendingPathComponent("expected/\(name).json"), encoding: .utf8)
    }

    static func expectedList(_ name: String) throws -> DrawList {
        try DrawList(binary: Data(contentsOf: dir.appendingPathComponent("expected/\(name).bin")))
    }

    /// The commands of a golden, from its binary.
    static func commands(_ name: String) throws -> [DrawCommand] { try expectedList(name).commands() }

    /// The JSON tree (as JSONSerialization builds it) of decoded commands, in the core's own shape,
    /// with every number as a Float — what the reader test compares with the core's JSON dump.
    static func tree(_ commands: [DrawCommand]) throws -> [Any] {
        func f(_ v: Float) -> Any { v == 0 ? 0 : v }
        func nums(_ v: [Float]) -> [Any] { v.map(f) }
        func paint(_ p: PaintData) -> [String: Any] {
            switch p {
            case .solid(let alpha, let c): return ["kind": "color", "alpha": f(alpha), "color": nums(c.values)]
            case .linear(let alpha, let m, let spread, let stops):
                return ["kind": "linear", "alpha": f(alpha), "matrix": nums(m.values), "spread": spreadName(spread), "stops": stops.map { ["offset": f($0.offset), "color": nums($0.color.values)] }]
            case .radial(let alpha, let m, let fx, let fy, let r0, let spread, let stops):
                return ["kind": "radial", "alpha": f(alpha), "matrix": nums(m.values), "fx": f(fx), "fy": f(fy), "r0": f(r0), "spread": spreadName(spread), "stops": stops.map { ["offset": f($0.offset), "color": nums($0.color.values)] }]
            }
        }
        func stroke(_ s: StrokeData) -> [String: Any] {
            ["width": f(s.width), "join": joinName(s.join), "cap": capName(s.cap), "miterLimit": f(s.miterLimit), "dashOffset": f(s.dashOffset), "dash": nums(s.dash)]
        }
        func path(_ p: PathData) throws -> [Any] {
            try p.segments().map { seg -> [Any] in
                switch seg {
                case .move(let x, let y): return ["M", f(x), f(y)]
                case .line(let x, let y): return ["L", f(x), f(y)]
                case .quad(let cx, let cy, let x, let y): return ["Q", f(cx), f(cy), f(x), f(y)]
                case .cubic(let a, let b, let c, let d, let x, let y): return ["C", f(a), f(b), f(c), f(d), f(x), f(y)]
                case .close: return ["Z"]
                }
            }
        }
        func text(_ t: TextData) -> [String: Any] {
            ["text": t.text, "x": f(t.x), "y": f(t.y), "maxWidth": f(t.maxWidth),
             "font": ["family": t.font.family, "size": f(t.font.size), "weight": t.font.weight, "italic": t.font.italic],
             "align": alignName(t.align), "baseline": baselineName(t.baseline), "letterSpacing": f(t.letterSpacing)]
        }
        return try commands.map { c -> [String: Any] in
            switch c {
            case .setTransform(let m): return ["cmd": "setTransform", "matrix": nums(m.values)]
            case .save: return ["cmd": "save"]
            case .restore: return ["cmd": "restore"]
            case .clip(let rule, let p): return ["cmd": "clip", "rule": ruleName(rule), "path": try path(p)]
            case .fillPath(let rule, let pt, let p): return ["cmd": "fillPath", "rule": ruleName(rule), "paint": paint(pt), "path": try path(p)]
            case .strokePath(let s, let pt, let p): return ["cmd": "strokePath", "stroke": stroke(s), "paint": paint(pt), "path": try path(p)]
            case .fillText(let t, let pt): var o = text(t); o["cmd"] = "fillText"; o["paint"] = paint(pt); return o
            case .strokeText(let t, let s, let pt): var o = text(t); o["cmd"] = "strokeText"; o["stroke"] = stroke(s); o["paint"] = paint(pt); return o
            case .drawImage(let surface, let src, let dst, let alpha): return ["cmd": "drawImage", "surface": surface, "src": nums(src.values), "dst": nums(dst.values), "alpha": f(alpha)]
            case .clearRect(let r): return ["cmd": "clearRect", "rect": nums(r.values)]
            }
        }
    }

    /// The core's JSON with every number rounded through Float (its numbers are the shortest decimals
    /// that round-trip a float32; the binary carries the float32 — the two meet at Float).
    static func froundTree(_ v: Any) -> Any {
        switch v {
        case let x as [Any]: return x.map(froundTree)
        case let x as [String: Any]: return x.mapValues(froundTree)
        case let x as NSNumber:
            if x === kCFBooleanTrue || x === kCFBooleanFalse { return x }
            let d = Float(x.doubleValue)
            return d == 0 ? 0 : d
        default: return v
        }
    }

    static func exactlyEqual(_ a: Any, _ b: Any) -> Bool {
        switch (a, b) {
        case let (x as [Any], y as [Any]): return x.count == y.count && zip(x, y).allSatisfy { exactlyEqual($0, $1) }
        case let (x as [String: Any], y as [String: Any]): return x.count == y.count && x.allSatisfy { k, v in y[k].map { exactlyEqual(v, $0) } ?? false }
        case let (x as NSNumber, y as NSNumber): return x.floatValue == y.floatValue && (x === kCFBooleanTrue) == (y === kCFBooleanTrue) && (x === kCFBooleanFalse) == (y === kCFBooleanFalse)
        case let (x as String, y as String): return x == y
        default: return false
        }
    }

    static func spreadName(_ s: Spread) -> String { switch s { case .pad: return "pad"; case .reflect: return "reflect"; case .repeat: return "repeat" } }
    static func joinName(_ j: LineJoin) -> String { switch j { case .miter: return "miter"; case .round: return "round"; case .bevel: return "bevel" } }
    static func capName(_ c: LineCap) -> String { switch c { case .butt: return "butt"; case .round: return "round"; case .square: return "square" } }
    static func ruleName(_ r: FillRule) -> String { r == .evenodd ? "evenodd" : "nonzero" }
    static func alignName(_ a: TextAlign) -> String { switch a { case .left: return "left"; case .center: return "center"; case .right: return "right"; case .start: return "start"; case .end: return "end" } }
    static func baselineName(_ b: TextBaseline) -> String { switch b { case .alphabetic: return "alphabetic"; case .top: return "top"; case .middle: return "middle"; case .bottom: return "bottom"; case .hanging: return "hanging"; case .ideographic: return "ideographic" } }
}
