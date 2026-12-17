//! The values of SVG attributes: numbers, lengths, transforms, and the `d` of a path.

use std::f64::consts::{FRAC_PI_2, TAU};

use crate::path::Path;
use crate::types::Matrix;

/// Reads a list of numbers and letters, separated by spaces and commas or by nothing.
pub(super) struct Scanner<'a> {
    s: &'a str,
}

impl<'a> Scanner<'a> {
    pub fn new(s: &'a str) -> Scanner<'a> {
        Scanner { s }
    }

    fn skip_separators(&mut self) {
        self.s = self.s.trim_start_matches(|c: char| c.is_ascii_whitespace() || c == ',');
    }

    /// The next number; None, with nothing consumed, when there is none here. One too large is 0.
    pub fn number(&mut self) -> Option<f32> {
        self.skip_separators();
        let b = self.s.as_bytes();
        let digits = |mut i: usize| {
            while b.get(i).is_some_and(u8::is_ascii_digit) {
                i += 1;
            }
            i
        };
        let int = matches!(b.first(), Some(b'+' | b'-')) as usize;
        let mut end = digits(int);
        let mut count = end - int;
        if b.get(end) == Some(&b'.') {
            let frac = digits(end + 1);
            count += frac - end - 1;
            end = frac;
        }
        if count == 0 {
            return None;
        }
        // An exponent has a digit: `2em` is 2 with a unit.
        if matches!(b.get(end), Some(b'e' | b'E')) {
            let exp = end + 1 + matches!(b.get(end + 1), Some(b'+' | b'-')) as usize;
            if digits(exp) > exp {
                end = digits(exp);
            }
        }
        let (number, rest) = self.s.split_at(end);
        self.s = rest;
        let v = number.parse::<f64>().unwrap_or(0.0) as f32;
        Some(if v.is_finite() { v } else { 0.0 })
    }

    pub fn numbers<const N: usize>(&mut self) -> Option<[f32; N]> {
        let mut out = [0.0; N];
        for v in &mut out {
            *v = self.number()?;
        }
        Some(out)
    }

    /// An arc's flag: one digit, which the next number may follow with no separator.
    fn flag(&mut self) -> Option<bool> {
        self.skip_separators();
        let on = match self.s.as_bytes().first()? {
            b'0' => false,
            b'1' => true,
            _ => return None,
        };
        self.s = &self.s[1..];
        Some(on)
    }

    fn letter(&mut self) -> Option<u8> {
        self.skip_separators();
        let c = *self.s.as_bytes().first().filter(|c| c.is_ascii_alphabetic())?;
        self.s = &self.s[1..];
        Some(c)
    }
}

/// 0..=1: a number or a percentage, with no other unit.
pub(super) fn unit(s: &str) -> Option<f32> {
    let mut scan = Scanner::new(s);
    let v = scan.number()?;
    let v = match scan.s.trim_ascii_end() {
        "" => v,
        "%" => v / 100.0,
        _ => return None,
    };
    Some(v.clamp(0.0, 1.0))
}

#[derive(Clone, Copy, Debug)]
pub(super) enum Length {
    Px(f32),
    Em(f32),
    /// 1 = 100 %
    Percent(f32),
}

impl Length {
    pub fn parse(s: &str) -> Option<Length> {
        let mut scan = Scanner::new(s);
        let v = scan.number()?;
        Some(match scan.s.as_bytes() {
            [b'%', ..] => Length::Percent(v / 100.0),
            [b'e', b'm', ..] => Length::Em(v),
            // The x-height of Helvetica.
            [b'e', b'x', ..] => Length::Em(v * 0.52),
            [b'p', b't', ..] => Length::Px(v * 96.0 / 72.0),
            [b'p', b'c', ..] => Length::Px(v * 16.0),
            [b'm', b'm', ..] => Length::Px(v * 96.0 / 25.4),
            [b'c', b'm', ..] => Length::Px(v * 96.0 / 2.54),
            [b'i', b'n', ..] => Length::Px(v * 96.0),
            _ => Length::Px(v),
        })
    }

    /// In px; `whole` is what 100 % is.
    pub fn px(self, whole: f32, font_size: f32) -> f32 {
        match self {
            Length::Px(v) => v,
            Length::Em(v) => v * font_size,
            Length::Percent(v) => v * whole,
        }
    }

    /// A position: a percentage counts from the viewport's `origin`.
    pub fn at(self, origin: f32, whole: f32, font_size: f32) -> f32 {
        self.px(whole, font_size) + if matches!(self, Length::Percent(_)) { origin } else { 0.0 }
    }
}

/// A transform list. None for a malformed one: the attribute is then as if it were not there.
pub(super) fn transform(s: &str) -> Option<Matrix> {
    let mut m = Matrix::IDENTITY;
    let separator = |c: char| c.is_ascii_whitespace() || c == ',';
    let mut rest = s.trim_matches(separator);
    while !rest.is_empty() && rest != "none" {
        let (name, after) = rest.split_once('(')?;
        let (args, tail) = after.split_once(')')?;
        rest = tail.trim_start_matches(separator);
        let mut scan = Scanner::new(args);
        let mut v = [0.0; 6];
        let mut n = 0;
        while let Some(x) = scan.number() {
            *v.get_mut(n)? = x;
            n += 1;
            // The units CSS writes.
            scan.s = scan.s.strip_prefix("px").or(scan.s.strip_prefix("deg")).unwrap_or(scan.s);
        }
        if !scan.s.is_empty() {
            return None;
        }
        let angle = v[0].to_radians();
        let step = match (name.trim_ascii_end(), n) {
            ("matrix", 6) => Matrix::from_words(&v),
            ("translate", 1 | 2) => Matrix::translation(v[0], v[1]),
            ("scale", 1) => Matrix::scaling(v[0], v[0]),
            ("scale", 2) => Matrix::scaling(v[0], v[1]),
            ("rotate", 1 | 3) => Matrix::translation(v[1], v[2]).mul(&Matrix::rotation(angle)).mul(&Matrix::translation(-v[1], -v[2])),
            ("skewX", 1) => Matrix::new(1.0, 0.0, libm::tanf(angle), 1.0, 0.0, 0.0),
            ("skewY", 1) => Matrix::new(1.0, libm::tanf(angle), 0.0, 1.0, 0.0, 0.0),
            _ => return None,
        };
        m = m.mul(&step);
    }
    Some(m)
}

/// A path's `d`, as far as it is well formed. A subpath with no segment is left out.
pub(super) fn path_data(d: &str) -> Path {
    let mut scan = Scanner::new(d);
    let mut pen = Pen::default();
    let mut command = 0;
    loop {
        // Operands with no letter before them repeat the last command, a moveto as a lineto.
        command = match (scan.letter(), command) {
            (Some(c), _) => c,
            (None, 0 | b'z' | b'Z') => break,
            (None, b'M') => b'L',
            (None, b'm') => b'l',
            (None, c) => c,
        };
        if pen.segment(command, &mut scan).is_none() {
            break;
        }
    }
    pen.path
}

#[derive(Default)]
struct Pen {
    path: Path,
    x: f32,
    y: f32,
    /// The current subpath's start, None before the first M.
    start: Option<(f32, f32)>,
    /// Its MOVE is in the path.
    started: bool,
    /// The last command's control point, for the smooth ones: of a cubic, of a quadratic.
    cubic: Option<(f32, f32)>,
    quad: Option<(f32, f32)>,
}

impl Pen {
    /// One command with its operands; None for an unknown or incomplete one, or before the first M.
    fn segment(&mut self, command: u8, scan: &mut Scanner) -> Option<()> {
        let (ox, oy) = if command.is_ascii_lowercase() { (self.x, self.y) } else { (0.0, 0.0) };
        let command = command.to_ascii_uppercase();
        if command != b'M' {
            self.start?;
        }
        let (cubic, quad) = (self.cubic.take(), self.quad.take());
        match command {
            b'M' => {
                let [x, y] = scan.numbers()?;
                (self.x, self.y) = (ox + x, oy + y);
                self.start = Some((self.x, self.y));
                self.started = false;
            }
            b'Z' => {
                if self.started {
                    self.path.close();
                }
                (self.x, self.y) = self.start?;
                self.started = false;
            }
            b'L' => {
                let [x, y] = scan.numbers()?;
                self.line(ox + x, oy + y);
            }
            b'H' => {
                let x = scan.number()?;
                self.line(ox + x, self.y);
            }
            b'V' => {
                let y = scan.number()?;
                self.line(self.x, oy + y);
            }
            b'C' => {
                let [x1, y1, x2, y2, x, y] = scan.numbers()?;
                self.curve([ox + x1, oy + y1, ox + x2, oy + y2, ox + x, oy + y]);
            }
            b'S' => {
                let [x2, y2, x, y] = scan.numbers()?;
                let (x1, y1) = self.reflected(cubic);
                self.curve([x1, y1, ox + x2, oy + y2, ox + x, oy + y]);
            }
            b'Q' => {
                let [x1, y1, x, y] = scan.numbers()?;
                self.quadratic(ox + x1, oy + y1, ox + x, oy + y);
            }
            b'T' => {
                let [x, y] = scan.numbers()?;
                let (x1, y1) = self.reflected(quad);
                self.quadratic(x1, y1, ox + x, oy + y);
            }
            b'A' => {
                let radii = scan.numbers()?;
                let flags = (scan.flag()?, scan.flag()?);
                let [x, y] = scan.numbers()?;
                self.arc(radii, flags, ox + x, oy + y);
            }
            _ => return None,
        }
        Some(())
    }

    fn reflected(&self, control: Option<(f32, f32)>) -> (f32, f32) {
        control.map_or((self.x, self.y), |(cx, cy)| (2.0 * self.x - cx, 2.0 * self.y - cy))
    }

    /// The path, at the current point.
    fn open(&mut self) -> &mut Path {
        if !self.started {
            self.started = true;
            self.path.move_to(self.x, self.y);
        }
        &mut self.path
    }

    fn line(&mut self, x: f32, y: f32) {
        self.open().line_to(x, y);
        (self.x, self.y) = (x, y);
    }

    fn curve(&mut self, [x1, y1, x2, y2, x, y]: [f32; 6]) {
        self.open().cubic_to(x1, y1, x2, y2, x, y);
        self.cubic = Some((x2, y2));
        (self.x, self.y) = (x, y);
    }

    fn quadratic(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.open().quad_to(x1, y1, x, y);
        self.quad = Some((x1, y1));
        (self.x, self.y) = (x, y);
    }

    /// The elliptical arc to (x, y) as cubics: the endpoint → center conversion of the SVG spec's
    /// implementation notes, in f64 (a flat arc of a large radius loses its center in f32).
    fn arc(&mut self, [rx, ry, rotation]: [f32; 3], (large, sweep): (bool, bool), x: f32, y: f32) {
        let [x0, y0, x1, y1] = [self.x, self.y, x, y].map(f64::from);
        let (mut rx, mut ry) = (f64::from(rx.abs()), f64::from(ry.abs()));
        // Half the chord.
        let (dx, dy) = ((x0 - x1) / 2.0, (y0 - y1) / 2.0);
        if rx < 1e-6 || ry < 1e-6 || dx * dx + dy * dy < 1e-13 {
            return self.line(x, y);
        }
        let (sin, cos) = libm::sincos(f64::from(rotation).to_radians());
        // The start, from the middle of the chord, along the ellipse's axes.
        let (px, py) = (cos * dx + sin * dy, cos * dy - sin * dx);
        let reach = ((px / rx) * (px / rx) + (py / ry) * (py / ry)).sqrt();
        if reach > 1.0 {
            rx *= reach;
            ry *= reach;
        }
        // On the unit circle: the start is u, the end -u, the center c.
        let (ux, uy) = (px / rx, py / ry);
        let len2 = ux * ux + uy * uy;
        let k = ((1.0 - len2).max(0.0) / len2).sqrt() * if large == sweep { -1.0 } else { 1.0 };
        let (cx, cy) = (k * uy, -k * ux);
        let a0 = libm::atan2(uy - cy, ux - cx);
        let mut delta = libm::atan2(-uy - cy, -ux - cx) - a0;
        if sweep && delta < 0.0 {
            delta += TAU;
        } else if !sweep && delta > 0.0 {
            delta -= TAU;
        }
        let point = |ex: f64, ey: f64| {
            let (ex, ey) = ((ex + cx) * rx, (ey + cy) * ry);
            ((cos * ex - sin * ey + (x0 + x1) / 2.0) as f32, (sin * ex + cos * ey + (y0 + y1) / 2.0) as f32)
        };
        let n = arc_pieces(delta);
        let step = delta / f64::from(n);
        let arm = 4.0 / 3.0 * libm::tan(step / 4.0);
        for i in 0..n {
            let (s0, c0) = libm::sincos(a0 + step * f64::from(i));
            let (s1, c1) = libm::sincos(a0 + step * f64::from(i + 1));
            let (p1, p2) = (point(c0 - arm * s0, s0 + arm * c0), point(c1 + arm * s1, s1 - arm * c1));
            // The last point is the one that was asked for.
            let end = if i + 1 == n { (x, y) } else { point(c1, s1) };
            self.open().cubic_to(p1.0, p1.1, p2.0, p2.1, end.0, end.1);
        }
        (self.x, self.y) = (x, y);
    }
}

/// How many cubics an arc takes: each at most 90°, and the hair a rounded endpoint adds.
fn arc_pieces(delta: f64) -> u32 {
    (delta.abs() / FRAC_PI_2 - 1e-3).ceil().clamp(1.0, 4.0) as u32
}
