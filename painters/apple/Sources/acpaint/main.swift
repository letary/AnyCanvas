// acpaint — a draw list painted by CoreGraphics, from the command line (for the owner's eye and the
// README images). macOS only (an executable target).
//
//   acpaint <list.bin> <out.png> [--size w h] [--white]
//
// A .bin is a draw list in the binary form of tests/golden/expected. The canvas is w × h device px
// (default 640 × 560: the list's extent is unknown); --white paints on a white card instead of
// transparency.
import Foundation
import AnyCanvasPainter

func fail(_ message: String) -> Never {
    FileHandle.standardError.write(Data((message + "\n").utf8))
    exit(1)
}

var args = Array(CommandLine.arguments.dropFirst())
guard args.count >= 2 else { fail("usage: acpaint <list.bin> <out.png> [--size w h] [--white]") }
let input = URL(fileURLWithPath: args.removeFirst())
let output = URL(fileURLWithPath: args.removeFirst())
var width = 640, height = 560, white = false
while !args.isEmpty {
    let a = args.removeFirst()
    switch a {
    case "--size": guard args.count >= 2, let w = Int(args.removeFirst()), let h = Int(args.removeFirst()) else { fail("--size w h") }; width = w; height = h
    case "--white": white = true
    default: fail("unknown option \(a)")
    }
}
guard input.pathExtension == "bin" else { fail("expected a .bin draw list") }

let list = try DrawList(binary: Data(contentsOf: input))
guard let ctx = Surface.makeContext(width: width, height: height) else { fail("no context") }
if white {
    ctx.setFillColor(Painter.cgColor(Color(r: 1, g: 1, b: 1, a: 1)))
    ctx.fill(CGRect(x: 0, y: 0, width: width, height: height))
}
try Painter().paint(ctx, list)
guard let png = Surface.png(ctx) else { fail("encode failed") }
try png.write(to: output)
print("\(output.path): \(width)x\(height), \(png.count) bytes")
