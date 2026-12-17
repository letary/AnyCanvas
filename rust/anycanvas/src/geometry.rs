//! Canvas2D's shapes as path verbs: arcs become cubics of at most 90° each.

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use crate::path::Path;
use crate::types::Matrix;

/// The cubic control-arm length of a quarter circle.
pub(crate) const KAPPA: f32 = 0.552_284_8;

/// The signed angle Canvas2D travels from a0 towards a1.
fn sweep(a0: f32, a1: f32, ccw: bool) -> f32 {
    let delta = a1 - a0;
    match ccw {
        false if delta >= TAU => TAU,
        true if delta <= -TAU => -TAU,
        false => match delta % TAU {
            d if d < 0.0 => d + TAU,
            d => d,
        },
        true => match delta % TAU {
            d if d > 0.0 => d - TAU,
            d => d,
        },
    }
}

/// The unit circle from `a0` by `delta`, through `m`. The path is already at its start.
fn unit_arc(out: &mut Path, m: &Matrix, a0: f32, delta: f32) {
    // Not `<`: a NaN sweep adds nothing.
    if !(delta.abs() >= 1e-7) {
        return;
    }
    // At most four: a sweep never passes a full turn.
    let n = (delta.abs() / FRAC_PI_2 - 1e-6).ceil().clamp(1.0, 4.0);
    let step = delta / n;
    let k = 4.0 / 3.0 * libm::tanf(step / 4.0);
    let mut a = a0;
    for _ in 0..n as u32 {
        let b = a + step;
        let (x1, y1) = (libm::cosf(a), libm::sinf(a));
        let (x2, y2) = (libm::cosf(b), libm::sinf(b));
        let c1 = m.apply(x1 - k * y1, y1 + k * x1);
        let c2 = m.apply(x2 + k * y2, y2 - k * x2);
        let end = m.apply(x2, y2);
        out.cubic_to(c1.0, c1.1, c2.0, c2.1, end.0, end.1);
        a = b;
    }
}

/// `ellipse(x, y, rx, ry, rotation, a0, a1, ccw)`: connected to the current point by a line when
/// there is one. Negative radii, where Canvas2D throws, draw nothing.
pub(crate) fn ellipse(out: &mut Path, [x, y, rx, ry, rotation, a0, a1]: [f32; 7], ccw: bool) {
    if !(rx >= 0.0 && ry >= 0.0) {
        return;
    }
    let m = Matrix::translation(x, y).mul(&Matrix::rotation(rotation)).mul(&Matrix::scaling(rx, ry));
    let (sx, sy) = m.apply(libm::cosf(a0), libm::sinf(a0));
    match out.current() {
        None => out.move_to(sx, sy),
        Some((cx, cy)) if (cx - sx).abs() > 1e-6 || (cy - sy).abs() > 1e-6 => out.line_to(sx, sy),
        Some(_) => {}
    }
    unit_arc(out, &m, a0, sweep(a0, a1, ccw));
}

pub(crate) fn arc_to(out: &mut Path, [x1, y1, x2, y2, r]: [f32; 5]) {
    let Some((x0, y0)) = out.current() else { return out.move_to(x1, y1) };
    if !(r >= 0.0) {
        return;
    }
    let (d0x, d0y, d2x, d2y) = (x0 - x1, y0 - y1, x2 - x1, y2 - y1);
    let (l0, l2) = ((d0x * d0x + d0y * d0y).sqrt(), (d2x * d2x + d2y * d2y).sqrt());
    let cross = d0x * d2y - d0y * d2x;
    if l0 < 1e-9 || l2 < 1e-9 || r == 0.0 || cross.abs() < 1e-9 {
        return out.line_to(x1, y1);
    }
    let (u0x, u0y, u2x, u2y) = (d0x / l0, d0y / l0, d2x / l2, d2y / l2);
    // Half the angle between the two rays, and how far along each its tangent point is.
    let half = libm::acosf((u0x * u2x + u0y * u2y).clamp(-1.0, 1.0)) / 2.0;
    let t = r / libm::tanf(half);
    let (t1x, t1y) = (x1 + u0x * t, y1 + u0y * t);
    let (t2x, t2y) = (x1 + u2x * t, y1 + u2y * t);
    // The center, on the bisector.
    let (bx, by) = (u0x + u2x, u0y + u2y);
    let to_center = r / libm::sinf(half) / (bx * bx + by * by).sqrt();
    let (cx, cy) = (x1 + bx * to_center, y1 + by * to_center);
    let a0 = libm::atan2f(t1y - cy, t1x - cx);
    let mut delta = libm::atan2f(t2y - cy, t2x - cx) - a0;
    if delta > PI {
        delta -= TAU;
    } else if delta < -PI {
        delta += TAU;
    }
    out.line_to(t1x, t1y);
    unit_arc(out, &Matrix::new(r, 0.0, 0.0, r, cx, cy), a0, delta);
}

pub(crate) fn rect(out: &mut Path, [x, y, w, h]: [f32; 4]) {
    out.move_to(x, y);
    out.line_to(x + w, y);
    out.line_to(x + w, y + h);
    out.line_to(x, y + h);
    out.close();
}

/// Elliptic corners rx × ry, each clamped to half its side.
pub(crate) fn round_rect(out: &mut Path, [mut x, mut y, mut w, mut h]: [f32; 4], rx: f32, ry: f32) {
    if w < 0.0 {
        (x, w) = (x + w, -w);
    }
    if h < 0.0 {
        (y, h) = (y + h, -h);
    }
    let (rx, ry) = (rx.min(w / 2.0), ry.min(h / 2.0));
    if !(rx > 0.0 && ry > 0.0) {
        return rect(out, [x, y, w, h]);
    }
    let (r, b) = (x + w, y + h);
    let (kx, ky) = (rx * (1.0 - KAPPA), ry * (1.0 - KAPPA));
    out.move_to(x + rx, y);
    if w > 2.0 * rx {
        out.line_to(r - rx, y);
    }
    out.cubic_to(r - kx, y, r, y + ky, r, y + ry);
    if h > 2.0 * ry {
        out.line_to(r, b - ry);
    }
    out.cubic_to(r, b - ky, r - kx, b, r - rx, b);
    if w > 2.0 * rx {
        out.line_to(x + rx, b);
    }
    out.cubic_to(x + kx, b, x, b - ky, x, b - ry);
    if h > 2.0 * ry {
        out.line_to(x, y + ry);
    }
    out.cubic_to(x, y + ky, x + kx, y, x + rx, y);
    out.close();
}
