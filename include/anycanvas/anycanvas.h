// AnyCanvas — the C face (rust/anycanvas, feature `capi`): SVG markup → a draw list (spec/draw.h) for
// a host that shows SVG itself. A canvas drawing needs no C face: the runtime, which is Rust too,
// interprets it and hands the host's painter the list.
//
// There is no context and no global state: every call may come from any thread, and a document may be
// drawn from several at once.
#pragma once

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

// A parsed document; immutable.
typedef struct ac_svg ac_svg;
// What owns a draw list.
typedef struct ac_list ac_list;

// A draw list: f32 words + a string table (NUL-terminated UTF-8).
typedef struct ac_drawlist {
  const float* words;
  int32_t wordCount;
  const char* const* strings;
  int32_t stringCount;
} ac_drawlist;

// Whether bytes of an unknown format are SVG (only the first 512 are looked at).
int ac_looks_like_svg(const void* data, size_t len);

// Parses markup (copied). Null when it is no document with a size. Free with ac_svg_free.
ac_svg* ac_svg_parse(const void* data, size_t len);
void ac_svg_free(ac_svg* svg);   // null is fine
// The natural size, px.
void ac_svg_size(const ac_svg* svg, float* width, float* height);

// The draw list of `svg` fitted into width × height device px, centered, its aspect kept (either ≤ 0:
// the natural size). A `tint` (RGBA 0..1) replaces every color; null = the document's own. `out` is
// valid until ac_list_free of what the call returns (never null).
ac_list* ac_svg_draw(const ac_svg* svg, float width, float height, const float* tint, ac_drawlist* out);
void ac_list_free(ac_list* list);   // null is fine

#ifdef __cplusplus
}
#endif
