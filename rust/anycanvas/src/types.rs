//! The values a draw list is made of. What a drawing state holds is cheap to clone (the lists are
//! shared), so a save is a copy of a few words.

use std::sync::Arc;

use crate::spec::{LineCap, LineJoin, Spread, TextAlign, TextBaseline};

/// A 2D affine transform, the Canvas2D / SVG layout: x' = a·x + c·y + e, y' = b·x + d·y + f.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Matrix {
    pub a: f32,
    pub b: f32,
    pub c: f32,
    pub d: f32,
    pub e: f32,
    pub f: f32,
}

impl Matrix {
    pub const IDENTITY: Matrix = Matrix::new(1.0, 0.0, 0.0, 1.0, 0.0, 0.0);

    pub const fn new(a: f32, b: f32, c: f32, d: f32, e: f32, f: f32) -> Matrix {
        Matrix { a, b, c, d, e, f }
    }

    /// Six operands in wire order.
    pub fn from_words(w: &[f32]) -> Matrix {
        Matrix::new(w[0], w[1], w[2], w[3], w[4], w[5])
    }

    pub const fn translation(x: f32, y: f32) -> Matrix {
        Matrix::new(1.0, 0.0, 0.0, 1.0, x, y)
    }

    pub const fn scaling(sx: f32, sy: f32) -> Matrix {
        Matrix::new(sx, 0.0, 0.0, sy, 0.0, 0.0)
    }

    pub fn rotation(rad: f32) -> Matrix {
        let (s, c) = (libm::sinf(rad), libm::cosf(rad));
        Matrix::new(c, s, -s, c, 0.0, 0.0)
    }

    /// `self ∘ m`: m first, then self — Canvas2D's `transform(m)` is ctm = ctm.mul(m).
    pub fn mul(&self, m: &Matrix) -> Matrix {
        Matrix {
            a: self.a * m.a + self.c * m.b,
            b: self.b * m.a + self.d * m.b,
            c: self.a * m.c + self.c * m.d,
            d: self.b * m.c + self.d * m.d,
            e: self.a * m.e + self.c * m.f + self.e,
            f: self.b * m.e + self.d * m.f + self.f,
        }
    }

    /// None for a singular transform, and for one whose numbers overflowed: it draws nothing.
    pub fn invert(&self) -> Option<Matrix> {
        let [a, b, c, d, e, f] = [self.a, self.b, self.c, self.d, self.e, self.f].map(f64::from);
        let det = a * d - b * c;
        if !(det.abs() > 1e-12) {
            return None;
        }
        let k = 1.0 / det;
        let inverse = [d * k, -b * k, -c * k, a * k, (c * f - d * e) * k, (b * e - a * f) * k].map(|v| v as f32);
        inverse.iter().all(|v| v.is_finite()).then(|| Matrix::from_words(&inverse))
    }

    pub fn apply(&self, x: f32, y: f32) -> (f32, f32) {
        (self.a * x + self.c * y + self.e, self.b * x + self.d * y + self.f)
    }
}

/// Straight (non-premultiplied) RGBA, 0..1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Color {
    pub const BLACK: Color = Color { r: 0.0, g: 0.0, b: 0.0, a: 1.0 };
    pub const TRANSPARENT: Color = Color { r: 0.0, g: 0.0, b: 0.0, a: 0.0 };

    /// A CSS color; None for what is no color.
    pub fn parse(css: &str) -> Option<Color> {
        anycanvas_css_color::parse(css).map(|c| Color { r: c.r, g: c.g, b: c.b, a: c.a })
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stop {
    pub offset: f32,
    pub color: Color,
}

/// A gradient as painters get it: at least two stops, sorted, offsets in 0..=1.
#[derive(Clone, Debug, PartialEq)]
pub struct Gradient {
    /// Gradient space → the command's user space. Linear: the axis is (0,0) → (1,0) and the matrix a
    /// similarity, so a painter can take it as two points. Radial: the end circle is the unit circle.
    pub matrix: Matrix,
    /// Radial: the start circle (fx, fy, r0) in gradient space. None = linear.
    pub focal: Option<[f32; 3]>,
    pub spread: Spread,
    pub stops: Arc<[Stop]>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Paint {
    Color(Color),
    Gradient(Gradient),
}

impl Paint {
    /// Canvas2D's createLinearGradient(x0, y0, x1, y1).
    pub fn linear(x0: f32, y0: f32, x1: f32, y1: f32, stops: Vec<Stop>) -> Paint {
        Paint::gradient(Matrix::new(x1 - x0, y1 - y0, y0 - y1, x1 - x0, x0, y0), None, stops)
    }

    /// Canvas2D's createRadialGradient(x0, y0, r0, x1, y1, r1).
    pub fn radial(x0: f32, y0: f32, r0: f32, x1: f32, y1: f32, r1: f32, stops: Vec<Stop>) -> Paint {
        // A zero end circle: Canvas2D paints the inverted cone; the circles swap roles, which is what
        // every painter can draw.
        let (cx, cy, r, fx, fy, fr) = if r1 > 0.0 {
            (x1, y1, r1, x0, y0, r0)
        } else if r0 > 0.0 {
            (x0, y0, r0, x1, y1, 0.0)
        } else {
            (x1, y1, 1e-6, x0, y0, r0)
        };
        Paint::gradient(Matrix::new(r, 0.0, 0.0, r, cx, cy), Some([(fx - cx) / r, (fy - cy) / r, fr / r]), stops)
    }

    /// One stop is a color, none is transparent.
    fn gradient(matrix: Matrix, focal: Option<[f32; 3]>, list: Vec<Stop>) -> Paint {
        match *canvas_stops(list) {
            [] => Paint::Color(Color::TRANSPARENT),
            [one] => Paint::Color(one.color),
            ref many => Paint::Gradient(Gradient { matrix, focal, spread: Spread::Pad, stops: many.into() }),
        }
    }
}

/// A canvas gradient's stops as painters get them: in order, offsets in 0..=1, the transparent ones
/// with a color.
fn canvas_stops(mut list: Vec<Stop>) -> Vec<Stop> {
    for s in &mut list {
        // Not clamp(): a NaN becomes 0.
        s.offset = if s.offset >= 0.0 { s.offset.min(1.0) } else { 0.0 };
    }
    list.sort_by(|a, b| a.offset.total_cmp(&b.offset));
    if list.len() < 2 { list } else { fade_transparent(&list) }
}

/// Fully transparent stops take the RGB of their neighbours, so that "yellow → transparent" fades the
/// yellow, as a CSS gradient does. Painters interpolate straight alpha, where CSS `transparent`, a
/// black, would pass through dark olive. A transparent stop between two different colors splits into two
/// coincident stops, one per side.
fn fade_transparent(stops: &[Stop]) -> Vec<Stop> {
    let mut out = Vec::with_capacity(stops.len() + 2);
    // The nearest visible stop on the left, and the index of the one on the right (looked for once
    // per run of transparent stops).
    let mut left: Option<Color> = None;
    let mut next = 0;
    for (i, s) in stops.iter().enumerate() {
        if s.color.a > 0.0 {
            left = Some(s.color);
            out.push(*s);
            continue;
        }
        if next <= i {
            next = (i + 1..stops.len()).find(|&k| stops[k].color.a > 0.0).unwrap_or(stops.len());
        }
        let right = stops.get(next).map(|s| s.color);
        let tinted = |c: Color| Stop { offset: s.offset, color: Color { a: s.color.a, ..c } };
        match (left, right) {
            (Some(l), Some(r)) if l != r => out.extend([tinted(l), tinted(r)]),
            (Some(c), _) | (None, Some(c)) => out.push(tinted(c)),
            (None, None) => out.push(*s),
        }
    }
    out
}

#[derive(Clone, Debug, PartialEq)]
pub struct Stroke {
    pub width: f32,
    pub join: LineJoin,
    pub cap: LineCap,
    pub miter_limit: f32,
    pub dash_offset: f32,
    /// Empty = solid; else an even count.
    pub dash: Arc<[f32]>,
}

impl Default for Stroke {
    /// Canvas2D's initial state.
    fn default() -> Stroke {
        Stroke { width: 1.0, join: LineJoin::Miter, cap: LineCap::Butt, miter_limit: 10.0, dash_offset: 0.0, dash: [].into() }
    }
}

/// A dash list as painters get it: an odd one repeated, an all-zero one solid.
pub(crate) fn dashes(list: &[f32]) -> Arc<[f32]> {
    if list.iter().all(|d| *d <= 0.0) {
        [].into()
    } else if list.len() % 2 == 1 {
        [list, list].concat().into()
    } else {
        list.into()
    }
}

/// A resolved font ([`Font::parse`]).
#[derive(Clone, Debug, PartialEq)]
pub struct Font {
    pub family: Arc<str>,
    /// px
    pub size: f32,
    /// 100..=900 (a CSS number up to 1000 passes)
    pub weight: i32,
    pub italic: bool,
}

impl Default for Font {
    /// Canvas2D's initial `10px sans-serif`.
    fn default() -> Font {
        Font { family: "sans-serif".into(), size: 10.0, weight: 400, italic: false }
    }
}

/// One line of text of a FILL_TEXT / STROKE_TEXT command.
#[derive(Clone, Debug, PartialEq)]
pub struct TextRun<'a> {
    pub text: &'a str,
    pub x: f32,
    pub y: f32,
    /// 0 = none
    pub max_width: f32,
    pub font: &'a Font,
    pub align: TextAlign,
    pub baseline: TextBaseline,
    /// px after every glyph
    pub letter_spacing: f32,
}
