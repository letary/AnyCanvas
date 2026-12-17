# AnyCanvas

One vector core for canvas drawings and SVG. An app draws through a Canvas2D-shaped API or hands
over SVG markup; a platform-free core in Rust turns both into one **draw list**; a thin painter per
platform replays it on the native 2D API. Same list everywhere, native text and pixels everywhere.

![AnyCanvas: recorders and SVG go into the core, the draw list goes out to the painters](docs/images/architecture.svg)

The same draw list, painted by Skia on the desktop (left), by `android.graphics` on a phone (middle)
and by CoreGraphics (right):

<p>
  <img src="docs/images/shapes-skia.png" width="32%" alt="the shapes golden painted by the web painter on Skia">
  <img src="docs/images/shapes-android.png" width="32%" alt="the same draw list painted by the Android painter on a phone">
  <img src="docs/images/shapes-coregraphics.png" width="32%" alt="the same draw list painted by the Apple painter on CoreGraphics">
</p>

SVG through the same core, `<text>` drawn with the platform's fonts:

<p>
  <img src="docs/images/tiger-skia.png" width="32%" alt="nanosvg's tiger, painted from the draw list">
  <img src="docs/images/text-skia.png" width="64%" alt="the SVG text golden: anchors, baselines, tspans, a rotation, a gradient fill">
</p>

## How it works

| piece | what it is |
|---|---|
| **opcode stream** | what a recorder writes: `Float32Array` + strings, the Canvas2D model (state, transforms, paths, fill / stroke / clip, text, images) plus gradients, dashes, fill rule, letter spacing. Defined in [spec/ops.h](spec/ops.h). |
| **core** | the crate [rust/anycanvas](rust/anycanvas), no platform code and no state: interprets the stream, parses SVG, resolves CSS colors and fonts, turns arcs into cubics, normalizes gradients. Its trigonometry is the `libm` crate's, so a list is the same bits on every platform. |
| **CSS colors** | ONE parser for canvas styles and SVG: the crate [rust/css-color](rust/css-color) (`no_std`, no dependencies) — hex 3/4/6/8, `rgb()` / `hsl()` in comma or space syntax, the 148 CSS Color 4 names, `transparent`, and `clear` (the one non-CSS alias). Its twin `parseCssColor` in `anycanvas-recorder` (TypeScript) is held bit-equal by `tests/golden/colors`. |
| **draw list** | what the core emits: ten commands with everything resolved — absolute transforms, RGBA, `(family size weight italic)`, path verbs, alpha on the paint. Defined in [spec/draw.h](spec/draw.h). |
| **painter** | a loop with one case per command on Canvas2D, `android.graphics`, tgfx or CoreGraphics. Fonts, shaping and image decoding are the platform's, through a few hooks. |

The three headers under `spec/` are the single source of every id: `bun spec/generate.ts` emits
them for TypeScript, Kotlin, Swift and Rust, painters switch over them exhaustively, and golden draw lists
pin the core's output. Text is never measured in the core, so goldens are deterministic.

## Use it

```rust
// Rust: the core
let mut list = DrawList::new();                       // reusable: each call replaces its content
anycanvas::interpret(&cmd, &refs, [px_w, px_h], device_px_ratio, &mut list);
let svg = Svg::parse(markup)?;                        // immutable, Send + Sync
svg.draw(&mut list, 256.0, 256.0, Some(tint));        // fitted; then hand list.words() / strings() to a painter
let file = anycanvas::encode::png(&rgba, w, h);       // feature `encode`
```

```ts
// TypeScript: record, then paint what the core returned (browser, OffscreenCanvas, node-canvas)
const c = new Recorder()
c.fillStyle = "#1e90ff"; c.roundRect(10, 10, 200, 80, 16).fill()
c.font = "bold 24px Inter"; c.fillText("hello", 20, 60)
const { cmd, refs } = c.stream()                      // → the core
paint(ctx, readDrawList(words, strings), { image: id => surfaces[id] })
```

```c
/* C: SVG for a host in another language (feature `capi`, include/anycanvas/anycanvas.h) */
ac_svg* svg = ac_svg_parse(data, len);
ac_drawlist list; ac_list* owner = ac_svg_draw(svg, 256, 256, NULL, &list);   /* replay it, then: */
ac_list_free(owner); ac_svg_free(svg);
```

## Layout

```
spec/              ops.h · draw.h · enums.h, generate.ts → gen/ (TS, Kotlin, Swift) and the core's spec.rs
rust/anycanvas/    the core: interpret.rs, svg/, list.rs, font.rs, json.rs; features encode (PNG / JPEG), capi
rust/css-color/    the CSS color parser
include/           the C face, anycanvas.h
recorders/ts/      Recorder (npm anycanvas-recorder)
painters/web/      reader + Canvas2D painter (npm anycanvas-web); replay.ts = the DIRECT painter:
                   an opcode stream on a Canvas2D context with no core (a page with no wasm)
painters/android/  Kotlin painter + the SVG binding (JNI over the C face), a Gradle library
painters/tgfx/     C++ painter sources with their own reader, compiled by the including build
painters/apple/    Swift painter over CoreGraphics + CoreText (SwiftPM, the manifest at the repo root)
tests/             bun (recorder, reader, painter, color twin), golden/ (the corpus the tests of every language read)
docs/images/       this README's pictures; `bun tests/ts/readme-images.ts` regenerates them from the goldens
```

A core is linked by its embedder: the Android and Apple packages carry the painter, not a binary.

## Build and test

```
cargo test --all-features           the core, the goldens, the encoder, colors
ANYCANVAS_BLESS=1 cargo test        rewrite the goldens after an intended change — review the diff
cargo run --example dump -- a.svg   the draw list of an SVG as JSON
bun install && bun test tests/ts    recorder, reader, web painter on Skia
painters/android: ./gradlew :anycanvas:assembleRelease
swift test                          reader and painter pixels on the Mac (CoreGraphics is the same API there)
swift run acpaint list.bin out.png  a draw list painted by CoreGraphics
```

The core's goldens are byte-equal on every platform.

## Limits

- Text is drawn by the platform: identical draw lists, different pixels.
- Canvas2D gradients only pad; Android's radial gradient is concentric (no focal point);
  `letterSpacing` on the web needs Chrome 99+ / Safari 17+. Gradient stops with alpha 0 take their
  neighbour's RGB in the core, so straight-alpha interpolators (Skia, tgfx) fade like the browser's
  premultiplied one; stops with partial alpha still differ slightly between the two.
- SVG: shapes, gradients (attributes inherited through `href`), dashes, transforms, opacity,
  `paint-order`, a tint override, the `<style>` rules of one class, `<text>` / `<tspan>` with anchor,
  baseline and letter-spacing, `<use>`, `<symbol>` and nested `<svg>` (a viewport of its own, clipped). A `<tspan>` without a position merges into its run (no metrics in the
  core), a `textPath` is drawn straight. No clip paths, masks, patterns, markers, filters or images:
  what they refer to is skipped, not drawn in place.
- SVG colors use the canvas grammar (a color's own alpha times the `*-opacity`); an invalid value
  ignores the declaration, as in a browser.

MIT.
