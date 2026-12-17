//! A draw list as deterministic JSON: `[`, one command object per line, `]`. Keys follow the payload
//! order of spec/draw.h; tools and the golden files read this text.
//!
//! Numbers are the shortest text that reads back to the same f32; NaN is `null`, an infinity
//! `1e38` / `-1e38`, -0 is `0`. Malformed words never panic: a command whose payload runs short is
//! written as far as it goes (missing words read as 0) and ends the dump, an unknown command is
//! `{"cmd":"?","unknown":true}`, a path stops at its first malformed verb with `["?"]`.

use std::borrow::Cow;
use std::ffi::CStr;
use std::fmt::Write;

use crate::list::DrawList;
use crate::path::Segments;
use crate::spec::{Draw, FillRule, LineCap, LineJoin, Paint, PathVerb, Spread, TextAlign, TextBaseline};

impl DrawList {
    /// [`dump`] of this list.
    pub fn to_json(&self) -> String {
        dump(self.words(), self.strings())
    }
}

/// The JSON of draw list words and their string table (a `CString`, a `&CStr`).
pub fn dump<S: AsRef<CStr>>(words: &[f32], strings: &[S]) -> String {
    let mut out = String::from("[");
    let mut rest = words;
    let mut first = true;
    while let [id, len, tail @ ..] = rest {
        // Not `< 0`: a NaN length ends the list too.
        if !(*len >= 0.0) || *len as usize > tail.len() {
            break;
        }
        let (payload, next) = tail.split_at(*len as usize);
        out.push_str(if first { "\n" } else { ",\n" });
        first = false;
        let mut d = Dump { out, words: payload, strings, ok: true };
        d.command(*id);
        out = d.out;
        if !d.ok {
            break;
        }
        rest = next;
    }
    out.push_str("\n]\n");
    out
}

/// Writes one command while reading its payload.
struct Dump<'a, S> {
    out: String,
    words: &'a [f32],
    strings: &'a [S],
    /// False once a read ran past the payload or met a bad count or string.
    ok: bool,
}

impl<'a, S: AsRef<CStr>> Dump<'a, S> {
    // ---- reading ----

    fn f(&mut self) -> f32 {
        match self.words.split_first() {
            Some((&v, rest)) => {
                self.words = rest;
                v
            }
            None => {
                self.ok = false;
                0.0
            }
        }
    }

    fn i(&mut self) -> i32 {
        self.f() as i32
    }

    /// A count word, then that many groups of `group` words.
    fn groups(&mut self, group: usize) -> &'a [f32] {
        let n = self.i();
        let len = usize::try_from(n).ok().and_then(|n| n.checked_mul(group)).filter(|&len| len <= self.words.len());
        let Some(len) = len else {
            self.ok = false;
            return &[];
        };
        let (taken, rest) = self.words.split_at(len);
        self.words = rest;
        taken
    }

    fn string(&mut self) -> Cow<'a, str> {
        let index = self.i();
        let strings = self.strings;
        match usize::try_from(index).ok().and_then(|i| strings.get(i)) {
            Some(s) => s.as_ref().to_string_lossy(),
            None => {
                self.ok = false;
                Cow::Borrowed("")
            }
        }
    }

    // ---- writing ----

    fn raw(&mut self, s: &str) {
        self.out.push_str(s);
    }

    fn num(&mut self, v: f32) {
        number(&mut self.out, v);
    }

    /// `,"key":` then the next float.
    fn key_num(&mut self, key: &str) {
        let _ = write!(self.out, ",\"{key}\":");
        let v = self.f();
        self.num(v);
    }

    /// `,"key":"name"` of the next word through an enum's names; `?` for no value of it.
    fn key_name(&mut self, key: &str, name: Option<&str>) {
        let _ = write!(self.out, ",\"{key}\":\"{}\"", name.unwrap_or("?"));
    }

    /// `[` the next n floats `]`.
    fn nums(&mut self, n: usize) {
        self.raw("[");
        for k in 0..n {
            if k > 0 {
                self.raw(",");
            }
            let v = self.f();
            self.num(v);
        }
        self.raw("]");
    }

    fn text(&mut self, s: &str) {
        self.raw("\"");
        for c in s.chars() {
            match c {
                '"' => self.raw("\\\""),
                '\\' => self.raw("\\\\"),
                '\n' => self.raw("\\n"),
                '\r' => self.raw("\\r"),
                '\t' => self.raw("\\t"),
                c if (c as u32) < 0x20 => {
                    let _ = write!(self.out, "\\u{:04x}", c as u32);
                }
                c => self.out.push(c),
            }
        }
        self.raw("\"");
    }

    // ---- payloads ----

    fn command(&mut self, id: f32) {
        let cmd = Draw::from_word(id);
        let _ = write!(self.out, "{{\"cmd\":\"{}\"", cmd.map_or("?", Draw::name));
        match cmd {
            Some(Draw::SetTransform) => {
                self.raw(",\"matrix\":");
                self.nums(6);
            }
            Some(Draw::Save | Draw::Restore) => {}
            Some(Draw::Clip) => {
                self.rule();
                self.path();
            }
            Some(Draw::FillPath) => {
                self.rule();
                self.paint();
                self.path();
            }
            Some(Draw::StrokePath) => {
                self.stroke();
                self.paint();
                self.path();
            }
            Some(cmd @ (Draw::FillText | Draw::StrokeText)) => {
                self.raw(",\"text\":");
                let text = self.string();
                self.text(&text);
                self.key_num("x");
                self.key_num("y");
                self.key_num("maxWidth");
                self.font();
                let align = TextAlign::from_word(self.f()).map(TextAlign::name);
                self.key_name("align", align);
                let baseline = TextBaseline::from_word(self.f()).map(TextBaseline::name);
                self.key_name("baseline", baseline);
                self.key_num("letterSpacing");
                if cmd == Draw::StrokeText {
                    self.stroke();
                }
                self.paint();
            }
            Some(Draw::DrawImage) => {
                let surface = self.i();
                let _ = write!(self.out, ",\"surface\":{surface},\"src\":");
                self.nums(4);
                self.raw(",\"dst\":");
                self.nums(4);
                self.key_num("alpha");
            }
            Some(Draw::ClearRect) => {
                self.raw(",\"rect\":");
                self.nums(4);
            }
            None => self.raw(",\"unknown\":true"),
        }
        self.raw("}");
    }

    fn rule(&mut self) {
        let rule = FillRule::from_word(self.f()).map(FillRule::name);
        self.key_name("rule", rule);
    }

    /// kind alpha (color | matrix [fx fy r0] spread nstops (offset color)*)
    fn paint(&mut self) {
        let kind = Paint::from_word(self.f());
        self.raw(",\"paint\":{\"kind\":");
        let _ = write!(self.out, "\"{}\",\"alpha\":", kind.map_or("?", Paint::name));
        let alpha = self.f();
        self.num(alpha);
        if kind == Some(Paint::Color) {
            self.raw(",\"color\":");
            self.nums(4);
            return self.raw("}");
        }
        self.raw(",\"matrix\":");
        self.nums(6);
        if kind == Some(Paint::Radial) {
            self.key_num("fx");
            self.key_num("fy");
            self.key_num("r0");
        }
        let spread = Spread::from_word(self.f()).map(Spread::name);
        self.key_name("spread", spread);
        self.raw(",\"stops\":[");
        for (k, stop) in self.groups(5).as_chunks::<5>().0.iter().enumerate() {
            self.raw(if k > 0 { ",{\"offset\":" } else { "{\"offset\":" });
            self.num(stop[0]);
            self.raw(",\"color\":[");
            for (j, &v) in stop[1..].iter().enumerate() {
                if j > 0 {
                    self.raw(",");
                }
                self.num(v);
            }
            self.raw("]}");
        }
        self.raw("]}");
    }

    /// width join cap miterLimit dashOffset ndash (dash)*
    fn stroke(&mut self) {
        self.raw(",\"stroke\":{\"width\":");
        let width = self.f();
        self.num(width);
        let join = LineJoin::from_word(self.f()).map(LineJoin::name);
        self.key_name("join", join);
        let cap = LineCap::from_word(self.f()).map(LineCap::name);
        self.key_name("cap", cap);
        self.key_num("miterLimit");
        self.key_num("dashOffset");
        self.raw(",\"dash\":[");
        for (k, &v) in self.groups(1).iter().enumerate() {
            if k > 0 {
                self.raw(",");
            }
            self.num(v);
        }
        self.raw("]}");
    }

    /// family size weight italic
    fn font(&mut self) {
        self.raw(",\"font\":{\"family\":");
        let family = self.string();
        self.text(&family);
        self.key_num("size");
        let (weight, italic) = (self.i(), self.i() != 0);
        let _ = write!(self.out, ",\"weight\":{weight},\"italic\":{italic}}}");
    }

    /// nwords (verb coords...)*
    fn path(&mut self) {
        let words = self.groups(1);
        self.raw(",\"path\":[");
        let mut used = 0;
        for (k, (verb, coords)) in Segments::of(words).enumerate() {
            let letter = match verb {
                PathVerb::Move => "M",
                PathVerb::Line => "L",
                PathVerb::Quad => "Q",
                PathVerb::Cubic => "C",
                PathVerb::Close => "Z",
            };
            let _ = write!(self.out, "{}[\"{letter}\"", if k > 0 { "," } else { "" });
            for &v in coords {
                self.raw(",");
                self.num(v);
            }
            self.raw("]");
            used += 1 + coords.len();
        }
        if used < words.len() {
            self.raw(if used > 0 { ",[\"?\"]" } else { "[\"?\"]" });
        }
        self.raw("]");
    }
}

/// The shortest text that reads back to the same f32 (Display's), JSON-safe.
fn number(out: &mut String, v: f32) {
    if v.is_nan() {
        out.push_str("null");
    } else if v.is_infinite() {
        out.push_str(if v > 0.0 { "1e38" } else { "-1e38" });
    } else if v == 0.0 {
        out.push('0');
    } else {
        let _ = write!(out, "{v}");
    }
}
