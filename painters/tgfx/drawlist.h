// The draw list as the tgfx painter reads it: the spec's enums, the resolved value types and a reader
// that walks the word buffer of spec/draw.h command by command. Read only: the core (rust/anycanvas)
// writes the lists.
#pragma once

#include "../../spec/enums.h"
#include "../../spec/draw.h"

#include <cstdint>
#include <string>
#include <vector>

namespace anycanvas {

// MSVC needs /Zc:preprocessor for these X-macros (sources.cmake).
#define AC_ENUM_MEMBER(NAME, VALUE) NAME = VALUE,
#define AC_DEFINE_ENUM(Name, MACRO) enum class Name : int32_t { MACRO(AC_ENUM_MEMBER) };
ANYCANVAS_ENUMS(AC_DEFINE_ENUM)
#undef AC_DEFINE_ENUM
#undef AC_ENUM_MEMBER

enum class Draw : int32_t {
#define AC_DRAW(NAME, ID, DOC) NAME = ID,
  ANYCANVAS_DRAW(AC_DRAW)
#undef AC_DRAW
};

// A 2D affine transform, Canvas2D / SVG layout: x' = a*x + c*y + e, y' = b*x + d*y + f.
struct Matrix { float a = 1, b = 0, c = 0, d = 1, e = 0, f = 0; };

struct Color { float r = 0, g = 0, b = 0, a = 1; };

struct Stop { float offset = 0; Color color; };

struct PaintData {
  Paint kind = Paint::COLOR;
  float alpha = 1;                 // multiplies the whole paint
  Color color;                     // COLOR
  Matrix m;                        // LINEAR / RADIAL: gradient space → user space
  float fx = 0, fy = 0, r0 = 0;    // RADIAL: the start circle (the end circle is the unit circle)
  Spread spread = Spread::PAD;
  std::vector<Stop> stops;
};

struct StrokeData {
  float width = 1;
  LineJoin join = LineJoin::MITER;
  LineCap cap = LineCap::BUTT;
  float miterLimit = 10;
  float dashOffset = 0;
  std::vector<float> dash;   // empty = solid
};

struct FontData {
  std::string family = "sans-serif";
  float size = 10;
  int32_t weight = 400;
  bool italic = false;
};

// Verb words + coordinates (spec/draw.h "path").
struct Path { std::vector<float> words; };

class DrawReader {
 public:
  DrawReader(const float* words, int32_t count, const char* const* strings, int32_t stringCount)
      : w_(words), n_(count), s_(strings), ns_(stringCount) {}

  // The next command: false at the end (or on a truncated header). `end` is the index after its payload.
  bool next(int32_t& cmd, int32_t& end);
  void seek(int32_t p) { pos_ = p; }
  bool ok() const { return ok_; }

  float f();
  int32_t i() { return (int32_t)f(); }
  const char* str();
  Color color();
  PaintData paint();
  StrokeData stroke();
  FontData font();
  Path path();
  Matrix matrix();

 private:
  const float* w_; int32_t n_; const char* const* s_; int32_t ns_;
  int32_t pos_ = 0;
  bool ok_ = true;
};

}  // namespace anycanvas
