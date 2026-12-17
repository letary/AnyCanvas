//! AnyCanvas: one vector core for canvas drawings and SVG.
//!
//! A canvas drawing arrives as an opcode stream (spec/ops.h, what a recorder writes) and an SVG as
//! markup. Both become ONE resolved [`DrawList`] (spec/draw.h), which a thin painter per platform
//! replays on its native 2D API. The core keeps no state and no pixels: every entry is a function
//! from its input to a list the caller owns.
//!
//! - [`interpret`] — an opcode stream → a draw list.
//! - [`Svg::parse`] + [`Svg::draw`] — markup → an immutable document (Send + Sync: parse it on any
//!   thread, draw it from any) → a draw list at a size.
//! - [`Font::parse`] — a CSS font shorthand, resolved as a text command resolves it.
//! - [`json`] — a draw list as deterministic JSON (tests, debugging).
//!
//! Text is never measured here: alignment, baselines and `maxWidth` are the painter's.

mod font;
mod geometry;
mod interpret;
pub mod json;
mod list;
mod path;
#[rustfmt::skip]
pub mod spec;
mod svg;
mod types;

#[cfg(feature = "capi")]
pub mod capi;
#[cfg(feature = "encode")]
pub mod encode;

pub use interpret::interpret;
pub use list::DrawList;
pub use path::Path;
pub use svg::{Svg, looks_like_svg};
pub use types::{Color, Font, Gradient, Matrix, Paint, Stop, Stroke, TextRun};
