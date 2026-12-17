//! The draw list and its writer: the word buffer of spec/draw.h + a string table.

use std::collections::HashMap;
use std::ffi::{CStr, CString};

use crate::path::Path;
use crate::spec::{self, Draw, FillRule};
use crate::types::{Color, Font, Matrix, Paint, Stroke, TextRun};

/// A resolved drawing. Reusable: [`DrawList::clear`] keeps the buffers.
#[derive(Clone, Debug, Default)]
pub struct DrawList {
    words: Vec<f32>,
    /// NUL-terminated: the painters behind a C face take them as they are.
    strings: Vec<CString>,
    interned: HashMap<Box<[u8]>, u32>,
}

impl DrawList {
    pub fn new() -> DrawList {
        DrawList::default()
    }

    pub fn words(&self) -> &[f32] {
        &self.words
    }

    pub fn strings(&self) -> &[CString] {
        &self.strings
    }

    pub fn string(&self, index: usize) -> Option<&CStr> {
        self.strings.get(index).map(|s| s.as_c_str())
    }

    pub fn clear(&mut self) {
        self.words.clear();
        self.strings.clear();
        self.interned.clear();
    }

    // ---- commands ----

    pub fn set_transform(&mut self, m: &Matrix) {
        self.command(Draw::SetTransform, |l| l.matrix(m));
    }

    pub fn save(&mut self) {
        self.command(Draw::Save, |_| {});
    }

    pub fn restore(&mut self) {
        self.command(Draw::Restore, |_| {});
    }

    /// The path commands take an optional transform for the path's points (a path authored in another
    /// space than the command's).
    pub fn clip(&mut self, rule: FillRule, path: &Path, m: Option<&Matrix>) {
        self.command(Draw::Clip, |l| {
            l.put(rule as u8 as f32);
            l.path(path, m);
        });
    }

    /// `alpha` multiplies the whole paint (globalAlpha, an SVG shape's opacity).
    pub fn fill_path(&mut self, rule: FillRule, paint: &Paint, alpha: f32, path: &Path, m: Option<&Matrix>) {
        self.command(Draw::FillPath, |l| {
            l.put(rule as u8 as f32);
            l.paint(paint, alpha);
            l.path(path, m);
        });
    }

    pub fn stroke_path(&mut self, stroke: &Stroke, paint: &Paint, alpha: f32, path: &Path, m: Option<&Matrix>) {
        self.command(Draw::StrokePath, |l| {
            l.stroke(stroke);
            l.paint(paint, alpha);
            l.path(path, m);
        });
    }

    pub fn fill_text(&mut self, run: &TextRun, paint: &Paint, alpha: f32) {
        self.command(Draw::FillText, |l| {
            l.text(run);
            l.paint(paint, alpha);
        });
    }

    pub fn stroke_text(&mut self, run: &TextRun, stroke: &Stroke, paint: &Paint, alpha: f32) {
        self.command(Draw::StrokeText, |l| {
            l.text(run);
            l.stroke(stroke);
            l.paint(paint, alpha);
        });
    }

    /// `src` is in the surface's device px, `dst` in user space (x y w h).
    pub fn draw_image(&mut self, surface: i32, src: [f32; 4], dst: [f32; 4], alpha: f32) {
        self.command(Draw::DrawImage, |l| {
            l.put(surface as f32);
            src.iter().chain(&dst).for_each(|&v| l.put(v));
            l.put(alpha);
        });
    }

    pub fn clear_rect(&mut self, rect: [f32; 4]) {
        self.command(Draw::ClearRect, |l| rect.iter().for_each(|&v| l.put(v)));
    }

    // ---- payloads ----

    fn command(&mut self, cmd: Draw, payload: impl FnOnce(&mut Self)) {
        self.words.extend([cmd as u8 as f32, 0.0]);
        let at = self.words.len();
        payload(self);
        self.words[at - 1] = (self.words.len() - at) as f32;
    }

    /// Folds -0, so that equal lists are equal words.
    fn put(&mut self, v: f32) {
        self.words.push(v + 0.0);
    }

    fn matrix(&mut self, m: &Matrix) {
        [m.a, m.b, m.c, m.d, m.e, m.f].iter().for_each(|&v| self.put(v));
    }

    fn color(&mut self, c: &Color) {
        [c.r, c.g, c.b, c.a].iter().for_each(|&v| self.put(v));
    }

    fn paint(&mut self, paint: &Paint, alpha: f32) {
        let g = match paint {
            Paint::Color(c) => {
                self.put(spec::Paint::Color as u8 as f32);
                self.put(alpha);
                return self.color(c);
            }
            Paint::Gradient(g) => g,
        };
        let kind = if g.focal.is_some() { spec::Paint::Radial } else { spec::Paint::Linear };
        self.put(kind as u8 as f32);
        self.put(alpha);
        self.matrix(&g.matrix);
        g.focal.iter().flatten().for_each(|&v| self.put(v));
        self.put(g.spread as u8 as f32);
        self.put(g.stops.len() as f32);
        for s in g.stops.iter() {
            self.put(s.offset);
            self.color(&s.color);
        }
    }

    fn stroke(&mut self, s: &Stroke) {
        [s.width, s.join as u8 as f32, s.cap as u8 as f32, s.miter_limit, s.dash_offset, s.dash.len() as f32].iter().for_each(|&v| self.put(v));
        s.dash.iter().for_each(|&v| self.put(v));
    }

    fn text(&mut self, r: &TextRun) {
        let text = self.intern(r.text);
        [text, r.x, r.y, r.max_width].iter().for_each(|&v| self.put(v));
        self.font(r.font);
        [r.align as u8 as f32, r.baseline as u8 as f32, r.letter_spacing].iter().for_each(|&v| self.put(v));
    }

    fn font(&mut self, f: &Font) {
        let family = self.intern(&f.family);
        [family, f.size, f.weight as f32, f.italic as u8 as f32].iter().for_each(|&v| self.put(v));
    }

    fn path(&mut self, path: &Path, m: Option<&Matrix>) {
        self.put(path.words().len() as f32);
        self.words.reserve(path.words().len());
        let Some(m) = m else { return path.words().iter().for_each(|&v| self.put(v)) };
        for (verb, p) in path.segments() {
            self.put(verb as u8 as f32);
            for &[x, y] in p.as_chunks::<2>().0 {
                let (x, y) = m.apply(x, y);
                self.put(x);
                self.put(y);
            }
        }
    }

    /// The word of string `s` in the table. A NUL ends it, as it does for the painters.
    fn intern(&mut self, s: &str) -> f32 {
        let bytes = s.as_bytes();
        let bytes = &bytes[..bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len())];
        if let Some(&i) = self.interned.get(bytes) {
            return i as f32;
        }
        let i = self.strings.len() as u32;
        self.strings.push(CString::new(bytes).unwrap_or_default());
        self.interned.insert(bytes.into(), i);
        i as f32
    }
}

