//! The properties of an element: the cascade (presentation attributes, then the rules of its classes,
//! then its `style`) and what each property sets.

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::Arc;

use super::value::{Length, Scanner, transform, unit};
use super::xml::{Event, Events, decode};
use crate::spec::{FillRule, LineCap, LineJoin, TextAlign, TextBaseline};
use crate::types::{Color, Matrix, Stroke, dashes};

/// A longer dash list is cut: each shape under a group carries a copy of it.
const MAX_DASHES: usize = 64;

#[derive(Clone, Debug)]
pub(super) enum Source {
    None,
    Color(Color),
    /// `currentColor`: the `color` of the element that paints.
    Current,
    /// A gradient's id, and the color for when there is no such gradient.
    Url(Arc<str>, Option<Color>),
}

impl Source {
    fn parse(value: &str) -> Option<Source> {
        if let Some((id, rest)) = value.strip_prefix("url(").and_then(|v| v.split_once(')')) {
            let id = id.trim_matches(|c: char| c.is_ascii_whitespace() || matches!(c, '"' | '\''));
            return Some(Source::Url(id.strip_prefix('#').unwrap_or(id).into(), Color::parse(rest)));
        }
        Some(match value {
            "none" => Source::None,
            v if v.eq_ignore_ascii_case("currentColor") => Source::Current,
            v => Source::Color(Color::parse(v)?),
        })
    }
}

/// What an element paints with. A child starts from its parent's copy; `opacity` and `matrix` are
/// products down the tree, so that a shape has its final ones.
#[derive(Clone, Debug)]
pub(super) struct Style {
    pub matrix: Matrix,
    /// The viewport x y w h, inside a nested `<svg>` or a used `<symbol>`: what percentages are of.
    /// None = the document's.
    pub view: Option<[f32; 4]>,
    pub opacity: f32,
    pub color: Color,
    pub fill: Source,
    pub fill_opacity: f32,
    pub fill_rule: FillRule,
    pub stroke: Source,
    pub stroke_opacity: f32,
    /// In the element's user space.
    pub line: Stroke,
    /// `paint-order` puts the stroke under the fill.
    pub stroke_first: bool,
    /// `display: none`, on the element or above it.
    pub removed: bool,
    /// `visibility`, which a child can turn on again.
    pub visible: bool,
    pub font_size: f32,
    pub font_family: Arc<str>,
    pub font_weight: i32,
    pub italic: bool,
    pub anchor: TextAlign,
    pub baseline: TextBaseline,
    pub letter_spacing: f32,
    /// Not inherited: of a gradient's stop, and of an element with a viewport.
    pub stop_color: Color,
    pub stop_opacity: f32,
    pub overflow_visible: bool,
}

impl Default for Style {
    fn default() -> Style {
        Style {
            matrix: Matrix::IDENTITY,
            view: None,
            opacity: 1.0,
            color: Color::BLACK,
            fill: Source::Color(Color::BLACK),
            fill_opacity: 1.0,
            fill_rule: FillRule::Nonzero,
            stroke: Source::None,
            stroke_opacity: 1.0,
            line: Stroke { miter_limit: 4.0, ..Stroke::default() },
            stroke_first: false,
            removed: false,
            visible: true,
            font_size: 16.0,
            font_family: "sans-serif".into(),
            font_weight: 400,
            italic: false,
            anchor: TextAlign::Start,
            baseline: TextBaseline::Alphabetic,
            letter_spacing: 0.0,
            stop_color: Color::BLACK,
            stop_opacity: 1.0,
            overflow_visible: false,
        }
    }
}

impl Style {
    /// The style of a child with these attributes. `diagonal` is what a percentage with no direction
    /// is of: the viewport's diagonal / √2.
    pub fn child(&self, attrs: &[(&str, &str)], rules: &Rules, diagonal: f32) -> Style {
        let mut st = Style { stop_color: Color::BLACK, stop_opacity: 1.0, overflow_visible: false, ..self.clone() };
        let attr = |name: &str| attrs.iter().rev().find(|(n, _)| *n == name).map_or("", |(_, v)| *v);
        let own = attrs.iter().map(|(n, v)| (*n, v.trim_ascii()));
        let all = own.chain(rules.of(attr("class"))).chain(declarations(attr("style"))).filter(|(_, v)| *v != "inherit");
        // What the other properties are relative to comes first.
        for (name, value) in all.clone() {
            match name {
                "font-size" => set(&mut st.font_size, Length::parse(value).map(|l| l.px(self.font_size, self.font_size)).filter(|s| *s >= 0.0)),
                "color" => set(&mut st.color, Color::parse(value)),
                _ => {}
            }
        }
        let (mut opacity, mut matrix) = (1.0, Matrix::IDENTITY);
        for (name, value) in all {
            match name {
                "opacity" => set(&mut opacity, unit(value)),
                "transform" => set(&mut matrix, transform(value)),
                _ => st.set(name, value, self, diagonal),
            }
        }
        st.opacity *= opacity;
        st.matrix = st.matrix.mul(&matrix);
        st
    }

    /// Sets a property; a value that is none of its values leaves it as it is.
    fn set(&mut self, name: &str, value: &str, parent: &Style, diagonal: f32) {
        let font_size = self.font_size;
        let length = |v: &str| Some(Length::parse(v)?.px(diagonal, font_size));
        match name {
            "fill" => set(&mut self.fill, Source::parse(value)),
            "fill-opacity" => set(&mut self.fill_opacity, unit(value)),
            "fill-rule" => {
                let rule = match value {
                    "nonzero" => Some(FillRule::Nonzero),
                    "evenodd" => Some(FillRule::Evenodd),
                    _ => None,
                };
                set(&mut self.fill_rule, rule);
            }
            "stroke" => set(&mut self.stroke, Source::parse(value)),
            "stroke-opacity" => set(&mut self.stroke_opacity, unit(value)),
            "stroke-width" => set(&mut self.line.width, length(value).filter(|w| *w >= 0.0)),
            "stroke-linecap" => {
                let cap = match value {
                    "butt" => Some(LineCap::Butt),
                    "round" => Some(LineCap::Round),
                    "square" => Some(LineCap::Square),
                    _ => None,
                };
                set(&mut self.line.cap, cap);
            }
            "stroke-linejoin" => {
                let join = match value {
                    "miter" => Some(LineJoin::Miter),
                    "round" => Some(LineJoin::Round),
                    "bevel" => Some(LineJoin::Bevel),
                    _ => None,
                };
                set(&mut self.line.join, join);
            }
            "stroke-miterlimit" => set(&mut self.line.miter_limit, Scanner::new(value).number().filter(|m| *m > 0.0)),
            "stroke-dasharray" => {
                let items = value.split(|c: char| c.is_ascii_whitespace() || c == ',').filter(|s| !s.is_empty()).take(MAX_DASHES);
                // `none` is no length, and neither is an item of a malformed list: solid.
                let list: Option<Vec<f32>> = items.map(|s| length(s).map(f32::abs)).collect();
                self.line.dash = dashes(&list.unwrap_or_default());
            }
            "stroke-dashoffset" => set(&mut self.line.dash_offset, length(value)),
            "paint-order" => {
                let at = |what: &str| value.find(what).unwrap_or(usize::MAX);
                self.stroke_first = at("stroke") < at("fill");
            }
            "display" => self.removed |= value == "none",
            "visibility" => self.visible = value == "visible",
            "font-family" => {
                // The first family of the list.
                let quoted = value.strip_prefix(['"', '\'']).and_then(|v| v.split(['"', '\'']).next());
                let family = quoted.or_else(|| value.split(',').next()).unwrap_or("").trim_ascii();
                if !family.is_empty() {
                    self.font_family = family.into();
                }
            }
            "font-weight" => {
                let weight = match value {
                    "normal" => Some(400),
                    "bold" => Some(700),
                    "bolder" => Some((parent.font_weight + 300).min(900)),
                    "lighter" => Some((parent.font_weight - 300).max(100)),
                    v => Scanner::new(v).number().map(|w| (w as i32).clamp(100, 900)),
                };
                set(&mut self.font_weight, weight);
            }
            "font-style" => self.italic = value.starts_with("italic") || value.starts_with("oblique"),
            "text-anchor" => {
                let anchor = match value {
                    "start" => Some(TextAlign::Start),
                    "middle" => Some(TextAlign::Center),
                    "end" => Some(TextAlign::End),
                    _ => None,
                };
                set(&mut self.anchor, anchor);
            }
            "dominant-baseline" | "alignment-baseline" => {
                self.baseline = match value {
                    "hanging" => TextBaseline::Hanging,
                    "middle" | "central" | "mathematical" => TextBaseline::Middle,
                    "text-before-edge" | "text-top" | "top" => TextBaseline::Top,
                    "text-after-edge" | "text-bottom" | "bottom" => TextBaseline::Bottom,
                    "ideographic" => TextBaseline::Ideographic,
                    _ => TextBaseline::Alphabetic,
                };
            }
            "letter-spacing" => self.letter_spacing = length(value).unwrap_or(0.0),
            "stop-color" => {
                let color = if value.eq_ignore_ascii_case("currentColor") { Some(self.color) } else { Color::parse(value) };
                set(&mut self.stop_color, color);
            }
            "stop-opacity" => set(&mut self.stop_opacity, unit(value)),
            "overflow" => self.overflow_visible = matches!(value, "visible" | "auto"),
            _ => {}
        }
    }
}

fn set<T>(slot: &mut T, value: Option<T>) {
    if let Some(v) = value {
        *slot = v;
    }
}

/// `name: value; …`
fn declarations(s: &str) -> impl Iterator<Item = (&str, &str)> + Clone {
    s.split(';').filter_map(|d| {
        let (name, value) = d.split_once(':')?;
        Some((name.trim_ascii(), value.trim_ascii().trim_end_matches("!important").trim_ascii_end()))
    })
}

/// The `<style>` rules that select one class (`.a, .b { … }`); the others are skipped.
#[derive(Default)]
pub(super) struct Rules {
    /// Each block's declarations, in the order of the document: of two, the later one wins.
    blocks: Vec<String>,
    by_class: HashMap<String, Vec<usize>>,
}

/// What an element may need from anywhere in the document, read ahead of the elements.
#[derive(Default)]
pub(super) struct Index<'a> {
    /// They hold for the elements before the `<style>` too.
    pub rules: Rules,
    /// Where each id's element starts, in a document with a `<use>`. Of two with one id, the first.
    pub ids: HashMap<Cow<'a, str>, Events<'a>>,
}

impl<'a> Index<'a> {
    pub fn new(markup: &'a str) -> Index<'a> {
        let mut index = Index::default();
        let uses = markup.contains("<use") || markup.contains(":use");
        if !uses && !markup.contains("style") {
            return index;
        }
        let mut inside = false;
        let mut css = String::new();
        let mut events = Events::new(markup);
        loop {
            let here = events.clone();
            let Some(event) = events.next() else { break };
            match event {
                Event::Open { name, empty, attrs } => {
                    let attr = |name: &str| attrs.iter().find(|(n, _)| *n == name).map(|(_, v)| v);
                    if name == "style" {
                        let kind = attr("type").map_or("", |v| v.trim_ascii());
                        inside = !empty && (kind.is_empty() || kind.eq_ignore_ascii_case("text/css"));
                    }
                    if uses && let Some(id) = attr("id") {
                        index.ids.entry(id.clone()).or_insert(here);
                    }
                }
                Event::Close("style") => inside = false,
                Event::Text(s) if inside => css.push_str(&decode(s)),
                Event::Raw(s) if inside => css.push_str(s),
                _ => {}
            }
        }
        index.rules.add(&css);
        index
    }
}

impl Rules {
    fn add(&mut self, css: &str) {
        // Comments out first: they can be anywhere.
        let mut text = String::with_capacity(css.len());
        let mut rest = css;
        while let Some((before, comment)) = rest.split_once("/*") {
            text.push_str(before);
            text.push(' ');
            rest = comment.split_once("*/").map_or("", |(_, r)| r);
        }
        text.push_str(rest);

        let mut rest = text.trim_ascii_start();
        while !rest.is_empty() {
            if rest.starts_with('@') {
                rest = after_at_rule(rest).trim_ascii_start();
                continue;
            }
            let Some((selectors, after)) = rest.split_once('{') else { break };
            let (body, after) = after.split_once('}').unwrap_or((after, ""));
            rest = after.trim_ascii_start();
            let block = self.blocks.len();
            for class in selectors.split(',').filter_map(|s| s.trim_ascii().strip_prefix('.')) {
                // Nothing but a name: no `.a .b`, `.a:hover`, `.a.b`.
                if class.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_') || c >= 0x80) {
                    self.by_class.entry(class.to_owned()).or_default().push(block);
                }
            }
            self.blocks.push(body.to_owned());
        }
    }

    /// The declarations for a `class` attribute.
    fn of(&self, classes: &str) -> impl Iterator<Item = (&str, &str)> + Clone {
        let mut blocks: Vec<usize> = classes.split_ascii_whitespace().filter_map(|c| self.by_class.get(c)).flatten().copied().collect();
        blocks.sort_unstable();
        blocks.dedup();
        blocks.into_iter().flat_map(|i| declarations(&self.blocks[i]))
    }
}

/// Past `@import …;` or `@media … { … }`, which are skipped.
fn after_at_rule(s: &str) -> &str {
    let mut depth = 0;
    for (i, c) in s.bytes().enumerate() {
        match c {
            b';' if depth == 0 => return &s[i + 1..],
            b'{' => depth += 1,
            b'}' if depth <= 1 => return &s[i + 1..],
            b'}' => depth -= 1,
            _ => {}
        }
    }
    ""
}
