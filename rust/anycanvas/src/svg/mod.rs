//! SVG markup → a document of resolved shapes → a draw list at any size.
//!
//! Supported: shapes, paths, groups, linear and radial gradients, dashes, opacity, the class rules of
//! a `<style>`, `<text>` / `<tspan>`, `<use>`, `<symbol>`, nested `<svg>`. Not drawn: clip paths,
//! masks, patterns, filters, images.
//! A document is read as a browser reads it; a malformed one gives what came before the damage.

mod gradient;
mod parse;
mod style;
mod value;
mod xml;

use crate::list::DrawList;
use crate::path::Path;
use crate::spec::{FillRule, TextAlign, TextBaseline};
use crate::types::{Color, Font, Matrix, Paint, Stroke, TextRun};

/// A parsed document. Immutable: one can be drawn from several threads.
#[derive(Debug)]
pub struct Svg {
    width: f32,
    height: f32,
    steps: Vec<Step>,
}

#[derive(Debug)]
#[allow(clippy::large_enum_variant)]   // nearly all of them are the large one
enum Step {
    Draw(Item),
    /// Up to the matching [`Step::Unclip`], nothing shows outside this path, in the document's px.
    Clip(Path),
    Unclip,
}

#[derive(Debug)]
struct Item {
    /// The item's space → the document's px.
    space: Matrix,
    shape: Shape,
    opacity: f32,
    /// The paint with an alpha of its own (a tint replaces both).
    fill: Option<(Paint, f32)>,
    stroke: Option<(Paint, f32)>,
    line: Stroke,
    stroke_first: bool,
}

#[derive(Debug)]
enum Shape {
    Path(Path, FillRule),
    Text(Text),
}

/// One line at a position.
#[derive(Debug)]
struct Text {
    text: String,
    x: f32,
    y: f32,
    font: Font,
    align: TextAlign,
    baseline: TextBaseline,
    letter_spacing: f32,
}

/// Whether bytes of an unknown format are SVG: `<svg` near the start.
pub fn looks_like_svg(data: &[u8]) -> bool {
    data[..data.len().min(512)].windows(4).any(|w| w.eq_ignore_ascii_case(b"<svg"))
}

impl Svg {
    /// None for what has no size: neither a width and height, nor a viewBox, nor anything drawn.
    pub fn parse(markup: &[u8]) -> Option<Svg> {
        parse::parse(&String::from_utf8_lossy(markup))
    }

    /// The natural size, px.
    pub fn size(&self) -> (f32, f32) {
        (self.width, self.height)
    }

    /// Replaces `out` with the document fitted into width × height device px, centered, its aspect
    /// kept (either ≤ 0: the natural size). `tint` replaces every color; a shape's opacity stays.
    pub fn draw(&self, out: &mut DrawList, width: f32, height: f32, tint: Option<Color>) {
        out.clear();
        let fit = if width > 0.0 && height > 0.0 {
            let s = (width / self.width).min(height / self.height);
            Matrix::new(s, 0.0, 0.0, s, (width - self.width * s) / 2.0, (height - self.height * s) / 2.0)
        } else {
            Matrix::IDENTITY
        };
        let tint = tint.map(|c| (Paint::Color(c), 1.0));
        let mut current = Matrix::IDENTITY;
        // The transform at each open clip, which its restore brings back.
        let mut clips = Vec::new();
        for step in &self.steps {
            let item = match step {
                Step::Draw(item) => item,
                Step::Clip(path) => {
                    out.save();
                    clips.push(current);
                    if current != fit {
                        out.set_transform(&fit);
                        current = fit;
                    }
                    out.clip(FillRule::Nonzero, path, None);
                    continue;
                }
                Step::Unclip => {
                    out.restore();
                    current = clips.pop().unwrap_or(Matrix::IDENTITY);
                    continue;
                }
            };
            let m = fit.mul(&item.space);
            if m.invert().is_none() {
                continue;
            }
            if m != current {
                out.set_transform(&m);
                current = m;
            }
            let colored = |own| tint.as_ref().unwrap_or(own);
            let fill = item.fill.as_ref().map(colored);
            let stroke = item.stroke.as_ref().map(colored);
            if item.stroke_first {
                item.stroke(out, stroke);
                item.fill(out, fill);
            } else {
                item.fill(out, fill);
                item.stroke(out, stroke);
            }
        }
    }
}

impl Item {
    fn fill(&self, out: &mut DrawList, paint: Option<&(Paint, f32)>) {
        let Some((paint, alpha)) = paint else { return };
        match &self.shape {
            Shape::Path(path, rule) => out.fill_path(*rule, paint, alpha * self.opacity, path, None),
            Shape::Text(text) => out.fill_text(&text.run(), paint, alpha * self.opacity),
        }
    }

    fn stroke(&self, out: &mut DrawList, paint: Option<&(Paint, f32)>) {
        let Some((paint, alpha)) = paint else { return };
        match &self.shape {
            Shape::Path(path, _) => out.stroke_path(&self.line, paint, alpha * self.opacity, path, None),
            Shape::Text(text) => out.stroke_text(&text.run(), &self.line, paint, alpha * self.opacity),
        }
    }
}

impl Text {
    fn run(&self) -> TextRun<'_> {
        TextRun {
            text: &self.text,
            x: self.x,
            y: self.y,
            max_width: 0.0,
            font: &self.font,
            align: self.align,
            baseline: self.baseline,
            letter_spacing: self.letter_spacing,
        }
    }
}
