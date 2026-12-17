# painters/apple

The Swift painter over CoreGraphics + CoreText, as one SwiftPM package whose manifest is the repo's
`Package.swift` (a target's path must be inside the package, and `spec/gen` is shared with every
other painter). iOS 15+ and macOS 12+: the painter uses no UIKit / AppKit, so the same code paints a
`UIView`'s context, a bitmap surface, or a test on the Mac.

```swift
import AnyCanvasPainter

struct Hooks: PainterHooks {
    func font(_ f: FontData) -> CTFont { FontRegistry.get(f) ?? Fonts.resolve(f) }   // registered fonts first
    func image(_ surface: Int32) -> CGImage? { surfaces[surface] }                    // your bitmaps
}
let painter = Painter(hooks: Hooks())

let list = DrawList(words: words, strings: strings)           // a list the core produced
let ctx = Surface.makeContext(width: pw, height: ph)!         // sRGB, transparent, y-down (the flip is its base CTM)
try painter.paint(ctx, list)                                  // or painter.paint(ctx, commands)
let rgba = Surface.straightRGBA(ctx)                          // straight RGBA8 for a texture
let image = Surface.image(ctx)                                // a CGImage snapshot (copy-on-write)

// In a UIView: draw(_ rect:)'s context is already y-down — paint straight into it.
override func draw(_ rect: CGRect) { try? painter.paint(UIGraphicsGetCurrentContext()!, commands) }
```

Two library products, Swift only. **`AnyCanvasPainter`**: the reader `DrawList` / `DrawCommand`,
`Painter`, `PainterHooks`, `Fonts`, `TextLine`, `Surface`. **`AnyCanvasSpec`**: the generated enums
from `spec/gen/Spec.swift` (never a copy): the painter's `switch` over `DrawCommand` has no `default`,
so a new draw command fails to compile here until it is handled. The core is Rust (`rust/anycanvas`)
and has no Swift binding here: the host links it and hands the painter its lists (LeCodes: the
runtime, and `SvgDocument` in `hosts/apple/lecodes-core` over the C API). `acpaint` (an executable,
macOS) paints a `.bin` draw list to a PNG.

## How it paints

- **The CTM at entry is the base** (a surface's y-flip, a view's offset). `SET_TRANSFORM` is absolute
  and CG has no setCTM, so the painter concatenates `target · applied⁻¹` (the Android rule); a
  singular matrix marks the state invisible — draws are skipped, a clip empties the clip. One
  `saveGState` wraps the replay so a list-level clip dies with the paint; `RESTORE` never pops it.
- **Colors** in one sRGB space, solids and gradient stops alike; the paint alpha multiplies a solid's
  alpha and is `setAlpha` around a gradient.
- **Gradients**: the path (or `replacePathWithStrokedPath()` for a stroke, with width / caps / dash
  honoured) is the clip, the paint's matrix is concatenated, and the gradient is drawn in GRADIENT
  space — linear from (0,0) to (1,0), radial from the start circle `(fx fy r0)` to the unit circle:
  CoreGraphics has a real focal point (Android / tgfx are concentric). `PAD` extends; CG has no tiling,
  so `REPEAT` / `REFLECT` extend the stop list over the clip's bounds in gradient space.
- **Text** goes through ONE `CTLine` (`TextLine`) for fill, stroke and measure: `kern` carries
  letterSpacing (a gap after every glyph, as CSS), `CTLineGetTypographicBounds` is the width a host's
  `measureText` reports and the painter aligns by, the baseline table is the tgfx / Android one
  (`hanging` = 0.8·ascent, `ideographic` = bottom). `maxWidth` condenses horizontally around the
  ALIGNED origin of the condensed box. `strokeText` is `CTLineDraw` in `.stroke` mode — a centered
  outline like the browser's; a gradient paint uses `.fillClip` / `.strokeClip` and draws the gradient
  through the glyphs.
- **Fonts** (`Fonts.resolve`, the default hook): an installed family by name, the generic families
  (`serif` → Times New Roman, `monospace` → Menlo, `sans-serif` / `system-ui` → the system font), the
  system font for an unknown name (never CoreText's Helvetica fallback); CSS weight → the system
  font's trait stops (100 −0.8 … 400 0 … 700 0.4 … 900 0.62), italic as a symbolic trait.
- **Images**: `cropping(to:)` in device px, drawn y-down by a local flip, `interpolationQuality = .high`.

## Tests

`swift test` on the Mac is the fast check; the same bundle on the phone simulator is the real one:

```
swift test
xcodebuild test -scheme AnyCanvas-Package -destination 'platform=iOS Simulator,name=iPhone 17'
swift run acpaint tests/golden/expected/svg-23.bin tiger.png --size 494 800 --white
```

The input is the golden draw lists `tests/golden/expected/*.bin` (the Rust golden test writes them),
read through `#filePath` (the simulator sees the Mac's files); the core itself is tested in Rust.
`ReaderTests` decode every `.bin` to the very commands its `.json` describes; `PainterTests` pin the
transform deltas in pixels (the Android cases), the shapes golden's colors at the web painter's
coordinates, every golden replayed (PNGs in `tests/out/apple`), determinism, the clip and restore
guards; `GradientTests` the axis, the focal point, `r0`, gradient strokes, the three spreads;
`TextTests` the ink under align / baseline / letterSpacing / maxWidth, the outline, gradient text,
the font hook and the default resolution; `ImageTests` the crop, the orientation, alpha, straight
pixels.
