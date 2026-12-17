//! `<linearGradient>` and `<radialGradient>`: what each element says, and the paint it makes for a
//! shape.

use std::collections::HashMap;
use std::sync::Arc;

use super::value::{Length, transform};
use crate::spec::Spread;
use crate::types::{Gradient, Matrix, Paint, Stop};

/// More stops than this are dropped: each shape that uses the gradient carries them all.
const MAX_STOPS: usize = 256;

/// A gradient element: None is what it leaves to the one it refers to.
pub(super) struct Def {
    radial: bool,
    href: Option<String>,
    /// gradientUnits = userSpaceOnUse (else the shape's bounding box)
    user_space: Option<bool>,
    transform: Option<Matrix>,
    spread: Option<Spread>,
    /// x1 y1 x2 y2, or cx cy r fx fy.
    coords: [Option<Length>; 5],
    stops: Vec<Stop>,
}

impl Def {
    pub fn new(radial: bool, attrs: &[(&str, &str)]) -> Def {
        let mut def = Def { radial, href: None, user_space: None, transform: None, spread: None, coords: [None; 5], stops: Vec::new() };
        for &(name, value) in attrs {
            match (name, radial) {
                ("x1", false) | ("cx", true) => def.coords[0] = Length::parse(value),
                ("y1", false) | ("cy", true) => def.coords[1] = Length::parse(value),
                ("x2", false) | ("r", true) => def.coords[2] = Length::parse(value),
                ("y2", false) | ("fx", true) => def.coords[3] = Length::parse(value),
                ("fy", true) => def.coords[4] = Length::parse(value),
                ("href", _) => def.href = value.strip_prefix('#').map(str::to_owned),
                // The old spelling gives way to the new one.
                ("xlink:href", _) if !attrs.iter().any(|(n, _)| *n == "href") => def.href = value.strip_prefix('#').map(str::to_owned),
                ("gradientUnits", _) => def.user_space = Some(value == "userSpaceOnUse"),
                ("gradientTransform", _) => def.transform = transform(value),
                ("spreadMethod", _) => {
                    def.spread = match value {
                        "pad" => Some(Spread::Pad),
                        "reflect" => Some(Spread::Reflect),
                        "repeat" => Some(Spread::Repeat),
                        _ => None,
                    }
                }
                _ => {}
            }
        }
        def
    }

    /// An offset never goes back.
    pub fn stop(&mut self, mut stop: Stop) {
        if self.stops.len() < MAX_STOPS {
            stop.offset = stop.offset.max(self.stops.last().map_or(0.0, |s| s.offset));
            self.stops.push(stop);
        }
    }
}

#[derive(Default)]
pub(super) struct Gradients {
    pub defs: Vec<Def>,
    /// Of two with one id, the first.
    pub ids: HashMap<String, usize>,
    resolved: HashMap<usize, Option<Resolved>>,
}

/// A gradient with everything it refers to filled in.
struct Resolved {
    radial: bool,
    user_space: bool,
    transform: Matrix,
    spread: Spread,
    coords: [Option<Length>; 5],
    stops: Arc<[Stop]>,
}

/// What a shape gives the gradient it is painted with. Rectangles are x y w h.
pub(super) struct Target {
    pub viewport: [f32; 4],
    /// None when they are not known (a text).
    pub bounds: Option<[f32; 4]>,
    pub font_size: f32,
    /// The shape's user space → the space it is drawn in.
    pub matrix: Matrix,
}

impl Gradients {
    pub fn contains(&self, id: &str) -> bool {
        self.ids.contains_key(id)
    }

    /// The paint of gradient `id`; None when it paints nothing.
    pub fn paint(&mut self, id: &str, target: &Target) -> Option<Paint> {
        let i = *self.ids.get(id)?;
        if !self.resolved.contains_key(&i) {
            let resolved = self.resolve(i);
            self.resolved.insert(i, resolved);
        }
        self.resolved[&i].as_ref()?.paint(target)
    }

    /// None for a gradient with no stops.
    fn resolve(&self, i: usize) -> Option<Resolved> {
        let first = &self.defs[i];
        // Up the references; a loop of them ends at the limit.
        let chain = || std::iter::successors(Some(first), |d| Some(&self.defs[*self.ids.get(d.href.as_ref()?)?])).take(32);
        Some(Resolved {
            radial: first.radial,
            user_space: chain().find_map(|d| d.user_space).unwrap_or(false),
            transform: chain().find_map(|d| d.transform).unwrap_or(Matrix::IDENTITY),
            spread: chain().find_map(|d| d.spread).unwrap_or(Spread::Pad),
            coords: core::array::from_fn(|k| chain().filter(|d| d.radial == first.radial).find_map(|d| d.coords[k])),
            // As they are: in SVG a stop's color and its opacity go their own ways, so a transparent
            // stop has a color that shows.
            stops: chain().find(|d| !d.stops.is_empty())?.stops.as_slice().into(),
        })
    }
}

impl Resolved {
    fn paint(&self, target: &Target) -> Option<Paint> {
        // What a gradient of no extent paints.
        let last = Some(Paint::Color(self.stops.last()?.color));
        if self.stops.len() == 1 {
            return last;
        }
        // The space the coordinates are in: the user space, or the unit square laid over the bounds.
        let ([vx, vy, vw, vh], space) = if self.user_space {
            (target.viewport, Matrix::IDENTITY)
        } else {
            let Some([x, y, w, h]) = target.bounds else { return last };
            if !(w > 0.0 && h > 0.0) {
                return None;
            }
            ([0.0, 0.0, 1.0, 1.0], Matrix::new(w, 0.0, 0.0, h, x, y))
        };
        let space = target.matrix.mul(&space).mul(&self.transform);
        let coord = |i: usize, default: f32, origin: f32, whole: f32| self.coords[i].unwrap_or(Length::Percent(default)).at(origin, whole, target.font_size);
        let (matrix, focal) = if self.radial {
            let (cx, cy) = (coord(0, 0.5, vx, vw), coord(1, 0.5, vy, vh));
            let r = coord(2, 0.5, 0.0, (vw * vw + vh * vh).sqrt() / std::f32::consts::SQRT_2);
            if !(r > 0.0) {
                return last;
            }
            // The focal point in radii from the center, which is its default.
            let fx = self.coords[3].map_or(0.0, |l| (l.at(vx, vw, target.font_size) - cx) / r);
            let fy = self.coords[4].map_or(0.0, |l| (l.at(vy, vh, target.font_size) - cy) / r);
            (space.mul(&Matrix::new(r, 0.0, 0.0, r, cx, cy)), Some([fx, fy, 0.0]))
        } else {
            let (x1, y1) = (coord(0, 0.0, vx, vw), coord(1, 0.0, vy, vh));
            let (dx, dy) = (coord(2, 1.0, vx, vw) - x1, coord(3, 0.0, vy, vh) - y1);
            let Some(m) = straight_axis(&space.mul(&Matrix::new(dx, dy, -dy, dx, x1, y1))) else { return last };
            (m, None)
        };
        if matrix.invert().is_none() {
            return last;
        }
        Some(Paint::Gradient(Gradient { matrix, focal, spread: self.spread, stops: self.stops.clone() }))
    }
}

/// The similarity that paints the same linear gradient as `m`. A skew or an uneven scale turns the
/// lines of equal color away from the axis' perpendicular; here the axis is put back across them.
fn straight_axis(m: &Matrix) -> Option<Matrix> {
    // The offset along the gradient is a linear function of the point; (gx, gy) is its slope.
    let inverse = m.invert()?;
    let (gx, gy) = (inverse.a, inverse.c);
    let len2 = gx * gx + gy * gy;
    let (a, b) = (gx / len2, gy / len2);
    (a.is_finite() && b.is_finite()).then(|| Matrix::new(a, b, -b, a, m.e, m.f))
}
