# painters/android

The Kotlin painter over `android.graphics.Canvas` and the SVG binding of the core, as one Gradle
library module (`:anycanvas`, package `io.letary.anycanvas`). Pure Kotlin: the module builds no `.so`.

```kotlin
val painter = Painter(object : PainterHooks {
    override fun typeface(font: FontData) = FontRegistry.get(font)   // registered fonts first
    override fun image(surface: Int) = surfaces[surface]              // your bitmaps
})
painter.paint(Canvas(bitmap), DrawList(words, strings))              // a list the core produced

Svg.parse(markup)?.use { svg -> painter.paint(canvas, svg.draw(w, h, tint = Color.RED)) }
if (Svg.looksLikeSvg(bytes)) { /* … */ }
```

`Svg` (`Svg.kt`) is the SVG half of the C API (`include/anycanvas/anycanvas.h`): `parse`, `width` /
`height`, `draw` (fitted into w × h device px, an optional ARGB tint), `looksLikeSvg`, `close`. A
document is immutable and may be drawn from any thread. Its natives are
`src/main/cpp/anycanvas_jni.cpp`, which the host compiles into its own native library next to the
Rust core (LeCodes: `liblecodes-core.so`); without that library loaded, the first call fails. The
painter never needs the binding.

The generated enums come from `spec/gen/Spec.kt` (a source dir of this module, never a copy): the
painter's `when` over `DrawCmd` is exhaustive, so a new draw command fails to compile here until it
is handled.

Build standalone: `./gradlew :anycanvas:assembleRelease`. Inside another Gradle build, include the
module by path (see `build.gradle.kts`). The painter's pixel tests live with the LeCodes renderer
(`renderers/android`, `CanvasPainterTest`).
