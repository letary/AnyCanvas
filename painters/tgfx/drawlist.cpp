#include "drawlist.h"

namespace anycanvas {

bool DrawReader::next(int32_t& cmd, int32_t& end) {
  if (!ok_ || pos_ + 2 > n_) return false;
  cmd = (int32_t)w_[pos_];
  const int32_t len = (int32_t)w_[pos_ + 1];
  if (len < 0 || pos_ + 2 + len > n_) { ok_ = false; return false; }
  pos_ += 2;
  end = pos_ + len;
  return true;
}

float DrawReader::f() {
  if (pos_ >= n_) { ok_ = false; return 0; }
  return w_[pos_++];
}

const char* DrawReader::str() {
  const int32_t id = i();
  if (id < 0 || id >= ns_ || !s_[id]) { ok_ = false; return ""; }
  return s_[id];
}

Color DrawReader::color() { Color c; c.r = f(); c.g = f(); c.b = f(); c.a = f(); return c; }

Matrix DrawReader::matrix() { Matrix m; m.a = f(); m.b = f(); m.c = f(); m.d = f(); m.e = f(); m.f = f(); return m; }

PaintData DrawReader::paint() {
  PaintData p;
  p.kind = (Paint)i();
  p.alpha = f();
  if (p.kind == Paint::COLOR) { p.color = color(); return p; }
  p.m = matrix();
  if (p.kind == Paint::RADIAL) { p.fx = f(); p.fy = f(); p.r0 = f(); }
  p.spread = (Spread)i();
  const int32_t n = i();
  if (n < 0 || pos_ + n * 5 > n_) { ok_ = false; return p; }
  p.stops.resize((size_t)n);
  for (auto& s : p.stops) { s.offset = f(); s.color = color(); }
  return p;
}

StrokeData DrawReader::stroke() {
  StrokeData s;
  s.width = f(); s.join = (LineJoin)i(); s.cap = (LineCap)i(); s.miterLimit = f(); s.dashOffset = f();
  const int32_t n = i();
  if (n < 0 || pos_ + n > n_) { ok_ = false; return s; }
  s.dash.resize((size_t)n);
  for (auto& d : s.dash) d = f();
  return s;
}

FontData DrawReader::font() {
  FontData fd;
  fd.family = str(); fd.size = f(); fd.weight = i(); fd.italic = i() != 0;
  return fd;
}

Path DrawReader::path() {
  Path p;
  const int32_t n = i();
  if (n < 0 || pos_ + n > n_) { ok_ = false; return p; }
  p.words.assign(w_ + pos_, w_ + pos_ + n);
  pos_ += n;
  return p;
}

}  // namespace anycanvas
