//! The document: elements → items. Shapes are collected as they come, in their own user space; what
//! depends on the whole document (gradients defined later, the viewport of one with no size) is
//! resolved at the end.

use std::f32::consts::SQRT_2;
use std::mem;

use super::gradient::{Def, Gradients, Target};
use super::style::{Rules, Source, Style};
use super::value::{Length, Scanner, path_data, unit};
use super::xml::{Event, Events, decode};
use super::{Item, Shape, Svg, Text};
use crate::geometry::{self, KAPPA};
use crate::path::Path;
use crate::spec::PathVerb;
use crate::types::{Color, Font, Matrix, Paint, Stop};

type Attrs<'s> = [(&'s str, &'s str)];

pub(super) fn parse(markup: &str) -> Option<Svg> {
    let rules = Rules::collect(markup);
    let mut p = Parser {
        rules: &rules,
        style: Style::default(),
        open: Vec::new(),
        undrawn: 0,
        root: None,
        gradients: Gradients::default(),
        shapes: Vec::new(),
        run: None,
    };
    for event in Events::new(markup) {
        match event {
            Event::Open { name, attrs, empty } => {
                let attrs: Vec<(&str, &str)> = attrs.iter().map(|(n, v)| (*n, v.as_ref())).collect();
                p.start(name, &attrs);
                if empty {
                    p.end();
                }
            }
            Event::Close(name) => p.close(name),
            Event::Text(s) => p.text(&decode(s)),
            Event::Raw(s) => p.text(s),
        }
    }
    while !p.open.is_empty() {
        p.end();
    }
    p.finish()
}

struct Parser<'a> {
    rules: &'a Rules,
    /// Of the innermost open element.
    style: Style,
    open: Vec<Open<'a>>,
    /// How many open elements have content that is only referred to.
    undrawn: usize,
    /// The outermost `<svg>`.
    root: Option<Root>,
    gradients: Gradients,
    shapes: Vec<(Shape, Style)>,
    /// The text run being collected, inside a `<text>`.
    run: Option<Run>,
}

struct Open<'a> {
    name: &'a str,
    /// The style around the element; None when it has none of its own.
    outer: Option<Style>,
    undrawn: bool,
    /// A `<text>`, or a `<tspan>` with a position.
    starts_run: bool,
}

#[derive(Default)]
struct Run {
    text: String,
    x: f32,
    y: f32,
}

impl<'a> Parser<'a> {
    /// The viewport x y w h: what percentages are of.
    fn viewport(&self) -> [f32; 4] {
        let Some(root) = &self.root else { return [0.0; 4] };
        root.view_box.unwrap_or([0.0, 0.0, root.width.unwrap_or(0.0), root.height.unwrap_or(0.0)])
    }

    fn start(&mut self, name: &'a str, attrs: &Attrs) {
        if name == "svg" && self.root.is_none() {
            self.root = Some(Root::new(attrs));
        }
        let mut open = Open { name, outer: None, undrawn: false, starts_run: false };
        match name {
            "defs" | "clipPath" | "mask" | "symbol" | "pattern" | "marker" => open.undrawn = true,
            "linearGradient" | "radialGradient" => {
                if let Some(id) = get(attrs, "id") {
                    self.gradients.ids.entry(id.to_owned()).or_insert(self.gradients.defs.len());
                }
                self.gradients.defs.push(Def::new(name == "radialGradient", attrs));
                open.outer = Some(self.enter(attrs));
            }
            "stop" => self.stop(attrs),
            "text" | "tspan" => {
                let outer = self.enter(attrs);
                let style = mem::replace(&mut self.style, outer.clone());
                open.starts_run = self.start_text(name == "text", &style, attrs);
                self.style = style;
                open.outer = Some(outer);
            }
            "svg" | "g" | "a" | "switch" => open.outer = Some(self.enter(attrs)),
            "path" | "rect" | "circle" | "ellipse" | "line" | "polyline" | "polygon" if self.undrawn == 0 => {
                let style = self.child(attrs);
                if !style.removed
                    && style.visible
                    && let Some(shape) = self.shape(name, &style, attrs)
                {
                    self.shapes.push((shape, style));
                }
            }
            _ => {}
        }
        self.undrawn += open.undrawn as usize;
        self.open.push(open);
    }

    fn child(&self, attrs: &Attrs) -> Style {
        let [_, _, w, h] = self.viewport();
        self.style.child(attrs, self.rules, diagonal(w, h))
    }

    /// The style becomes the element's; the one around it is returned.
    fn enter(&mut self, attrs: &Attrs) -> Style {
        let style = self.child(attrs);
        mem::replace(&mut self.style, style)
    }

    /// The innermost open element ends.
    fn end(&mut self) {
        let Some(open) = self.open.pop() else { return };
        if open.starts_run {
            self.end_run();
            if open.name == "text" {
                self.run = None;
            }
        }
        self.undrawn -= open.undrawn as usize;
        if let Some(outer) = open.outer {
            self.style = outer;
        }
    }

    /// An end tag: what was left open inside the element ends with it; one with no start is nothing.
    fn close(&mut self, name: &str) {
        // Not searched to the bottom, so that a pile of stray end tags stays linear.
        let depth = self.open.iter().rev().take(64).position(|o| o.name == name);
        for _ in 0..depth.map_or(0, |d| d + 1) {
            self.end();
        }
    }

    // ---- shapes ----

    fn shape(&self, name: &str, style: &Style, attrs: &Attrs) -> Option<Shape> {
        let [vx, vy, vw, vh] = self.viewport();
        let length = |name: &str| Length::parse(get(attrs, name)?);
        let x = |name: &str| length(name).map_or(0.0, |l| l.at(vx, vw, style.font_size));
        let y = |name: &str| length(name).map_or(0.0, |l| l.at(vy, vh, style.font_size));
        // A negative size is an error: as if it were not there.
        let size = |name: &str, whole: f32| length(name).map(|l| l.px(whole, style.font_size)).filter(|v| *v >= 0.0);
        let mut path = Path::default();
        match name {
            "path" => path = path_data(get(attrs, "d")?),
            "rect" => {
                let (w, h) = (size("width", vw)?, size("height", vh)?);
                if w == 0.0 || h == 0.0 {
                    return None;
                }
                let (rx, ry) = (size("rx", vw), size("ry", vh));
                geometry::round_rect(&mut path, [x("x"), y("y"), w, h], rx.or(ry).unwrap_or(0.0), ry.or(rx).unwrap_or(0.0));
            }
            "circle" => {
                let r = size("r", diagonal(vw, vh))?;
                oval(&mut path, x("cx"), y("cy"), r, r);
            }
            "ellipse" => {
                let (rx, ry) = (size("rx", vw), size("ry", vh));
                oval(&mut path, x("cx"), y("cy"), rx.or(ry)?, ry.or(rx)?);
            }
            "line" => {
                path.move_to(x("x1"), y("y1"));
                path.line_to(x("x2"), y("y2"));
            }
            // polyline, polygon
            _ => {
                let mut scan = Scanner::new(get(attrs, "points")?);
                while let Some([x, y]) = scan.numbers() {
                    path.line_to(x, y);
                }
                // A point alone is no shape.
                path.segments().nth(1)?;
                if name == "polygon" {
                    path.close();
                }
            }
        }
        (!path.is_empty()).then_some(Shape::Path(path, style.fill_rule))
    }

    // ---- text ----

    /// Starts a run for a `<text>`, or for a `<tspan>` that has a position; whether it did. A
    /// `<tspan>` without one goes on with the run around it: nothing is measured here, so there is no
    /// pen to advance. For the same reason the text after a positioned `<tspan>` needs a position of
    /// its own. `style` is the element's; the parser's is still the one around it.
    fn start_text(&mut self, text: bool, style: &Style, attrs: &Attrs) -> bool {
        if self.run.is_some() == text {
            return false;
        }
        let [vx, vy, vw, vh] = self.viewport();
        let coord = |name: &str, origin: f32, whole: f32| Some(Length::parse(get(attrs, name)?)?.at(origin, whole, style.font_size));
        let (x, y) = (coord("x", vx, vw), coord("y", vy, vh));
        let (dx, dy) = (coord("dx", 0.0, vw), coord("dy", 0.0, vh));
        if !text && x.or(y).or(dx).or(dy).is_none() {
            return false;
        }
        self.end_run();
        let run = self.run.get_or_insert_default();
        run.x = x.unwrap_or(run.x) + dx.unwrap_or(0.0);
        run.y = y.unwrap_or(run.y) + dy.unwrap_or(0.0);
        true
    }

    /// Character data, its white space collapsed.
    fn text(&mut self, s: &str) {
        // Not what is inside a <title> or another element of the <text>. A text on a path is drawn
        // straight.
        if !self.open.last().is_some_and(|o| matches!(o.name, "text" | "tspan" | "a" | "textPath")) {
            return;
        }
        let Some(run) = &mut self.run else { return };
        for c in s.chars() {
            if !c.is_ascii_whitespace() {
                run.text.push(c);
            } else if !run.text.is_empty() && !run.text.ends_with(' ') {
                run.text.push(' ');
            }
        }
    }

    /// The characters collected become an item of the current style; the position stays.
    fn end_run(&mut self) {
        let Some(run) = &mut self.run else { return };
        let mut text = mem::take(&mut run.text);
        text.truncate(text.trim_end_matches(' ').len());
        let st = &self.style;
        if text.is_empty() || st.font_size <= 0.0 || self.undrawn > 0 || st.removed || !st.visible {
            return;
        }
        let line = Text {
            text,
            x: run.x,
            y: run.y,
            font: Font { family: st.font_family.clone(), size: st.font_size, weight: st.font_weight, italic: st.italic },
            align: st.anchor,
            baseline: st.baseline,
            letter_spacing: st.letter_spacing,
        };
        self.shapes.push((Shape::Text(line), st.clone()));
    }

    fn stop(&mut self, attrs: &Attrs) {
        if !self.open.last().is_some_and(|o| matches!(o.name, "linearGradient" | "radialGradient")) {
            return;
        }
        let style = self.child(attrs);
        let Some(def) = self.gradients.defs.last_mut() else { return };
        let offset = get(attrs, "offset").and_then(unit).unwrap_or(0.0);
        def.stop(Stop { offset, color: fade(style.stop_color, style.stop_opacity) });
    }

    fn finish(mut self) -> Option<Svg> {
        let root = self.root.take().unwrap_or_default();
        let (width, height, view) = root.frame(&self.shapes)?;
        let to_px = root.align.matrix(view, width, height);
        let mut gradients = self.gradients;
        let items = self.shapes.into_iter().filter_map(|(shape, style)| item(shape, &style, &to_px, view, &mut gradients)).collect();
        Some(Svg { width, height, items })
    }
}

/// None for what paints nothing.
fn item(shape: Shape, style: &Style, to_px: &Matrix, viewport: [f32; 4], gradients: &mut Gradients) -> Option<Item> {
    let matrix = to_px.mul(&style.matrix);
    matrix.invert()?;
    let mut line = style.line.clone();
    let stroked = line.width > 0.0 && !matches!(style.stroke, Source::None);
    // A path goes to the document's px, so that replaying the document is one transform. A text, and
    // a stroke the transform would deform, stay in their own space.
    let scale = (matrix.a * matrix.a + matrix.b * matrix.b).sqrt();
    let other = (matrix.c * matrix.c + matrix.d * matrix.d).sqrt();
    let skew = matrix.a * matrix.c + matrix.b * matrix.d;
    let even = (other - scale).abs() <= 1e-3 * scale && skew.abs() <= 1e-3 * scale * scale;
    let bake = matches!(shape, Shape::Path(..)) && (even || !stroked);

    let bounds = match &shape {
        Shape::Path(path, _) => bounds(path, &Matrix::IDENTITY),
        Shape::Text(_) => None,
    };
    let target = Target { viewport, bounds, font_size: style.font_size, matrix: if bake { matrix } else { Matrix::IDENTITY } };
    let mut paint = |source: &Source, opacity: f32| {
        let solid = |c: Color| Some((Paint::Color(fade(c, opacity)), 1.0));
        match source {
            Source::None => None,
            Source::Color(c) => solid(*c),
            Source::Current => solid(style.color),
            Source::Url(id, _) if gradients.contains(id) => gradients.paint(id, &target).map(|p| (p, opacity)),
            Source::Url(_, fallback) => fallback.and_then(solid),
        }
    };
    let fill = paint(&style.fill, style.fill_opacity);
    let stroke = if stroked { paint(&style.stroke, style.stroke_opacity) } else { None };
    if fill.is_none() && stroke.is_none() {
        return None;
    }

    let shape = match shape {
        Shape::Path(mut path, rule) => {
            if bake {
                path.transform(&matrix);
                line.width *= scale;
                line.dash_offset *= scale;
                line.dash = line.dash.iter().map(|d| d * scale).collect();
            }
            Shape::Path(path, rule)
        }
        text => text,
    };
    // Numbers that overflowed are nothing to hand a painter.
    let finite = |v: &f32| v.is_finite();
    let drawable = match &shape {
        Shape::Path(path, _) => path.words().iter().all(finite),
        Shape::Text(t) => [t.x, t.y, t.font.size, t.letter_spacing].iter().all(finite),
    };
    if !drawable || ![line.width, line.dash_offset].iter().chain(line.dash.iter()).all(finite) {
        return None;
    }
    let space = if bake { Matrix::IDENTITY } else { matrix };
    Some(Item { space, shape, opacity: style.opacity, fill, stroke, line, stroke_first: style.stroke_first })
}

fn fade(c: Color, opacity: f32) -> Color {
    Color { a: c.a * opacity, ..c }
}

// ---- the viewport -------------------------------------------------------------------------------

#[derive(Default)]
struct Root {
    width: Option<f32>,
    height: Option<f32>,
    /// x y w h
    view_box: Option<[f32; 4]>,
    align: Align,
}

/// preserveAspectRatio.
enum Align {
    Stretch,
    /// Where the content goes: 0 = start, 0.5 = middle, 1 = end.
    Uniform { x: f32, y: f32, slice: bool },
}

impl Root {
    fn new(attrs: &Attrs) -> Root {
        let size = |name: &str| match Length::parse(get(attrs, name)?)? {
            // Of the page: no size of the document's own.
            Length::Percent(_) => None,
            l => Some(l.px(0.0, 16.0)).filter(|v| *v > 0.0),
        };
        let view_box = get(attrs, "viewBox").and_then(|v| Scanner::new(v).numbers()).filter(|[_, _, w, h]| *w > 0.0 && *h > 0.0);
        let align = get(attrs, "preserveAspectRatio").map(Align::parse).unwrap_or_default();
        Root { width: size("width"), height: size("height"), view_box, align }
    }

    /// The document's size, px, and the rectangle of the user space that fills it.
    fn frame(&self, shapes: &[(Shape, Style)]) -> Option<(f32, f32, [f32; 4])> {
        let (width, height, view) = match (self.view_box, self.width, self.height) {
            // One side alone gives the other by the viewBox's aspect.
            (Some(v), Some(w), None) => (w, w * v[3] / v[2], v),
            (Some(v), None, Some(h)) => (h * v[2] / v[3], h, v),
            (Some(v), w, h) => (w.unwrap_or(v[2]), h.unwrap_or(v[3]), v),
            (None, Some(w), Some(h)) => (w, h, [0.0, 0.0, w, h]),
            (None, w, h) => {
                // What is drawn says the rest.
                let [x, y, ew, eh] = extent(shapes)?;
                let (x, w) = w.map_or((x, ew), |w| (0.0, w));
                let (y, h) = h.map_or((y, eh), |h| (0.0, h));
                (w, h, [x, y, w, h])
            }
        };
        (width > 0.0 && height > 0.0 && width.is_finite() && height.is_finite()).then_some((width, height, view))
    }
}

impl Default for Align {
    fn default() -> Align {
        Align::Uniform { x: 0.5, y: 0.5, slice: false }
    }
}

impl Align {
    fn parse(s: &str) -> Align {
        if s.contains("none") {
            return Align::Stretch;
        }
        let place = |min: &str, max: &str| match () {
            _ if s.contains(min) => 0.0,
            _ if s.contains(max) => 1.0,
            _ => 0.5,
        };
        Align::Uniform { x: place("xMin", "xMax"), y: place("YMin", "YMax"), slice: s.contains("slice") }
    }

    /// The rectangle x y w h → width × height px.
    fn matrix(&self, [x, y, w, h]: [f32; 4], width: f32, height: f32) -> Matrix {
        let (sx, sy) = (width / w, height / h);
        match *self {
            Align::Stretch => Matrix::new(sx, 0.0, 0.0, sy, -x * sx, -y * sy),
            Align::Uniform { x: ax, y: ay, slice } => {
                let s = if slice { sx.max(sy) } else { sx.min(sy) };
                Matrix::new(s, 0.0, 0.0, s, (width - w * s) * ax - x * s, (height - h * s) * ay - y * s)
            }
        }
    }
}

// ---- geometry -----------------------------------------------------------------------------------

/// The last attribute of that name.
fn get<'s>(attrs: &Attrs<'s>, name: &str) -> Option<&'s str> {
    attrs.iter().rev().find(|(n, _)| *n == name).map(|(_, v)| *v)
}

/// What a percentage with no direction is of.
fn diagonal(w: f32, h: f32) -> f32 {
    (w * w + h * h).sqrt() / SQRT_2
}

fn oval(path: &mut Path, cx: f32, cy: f32, rx: f32, ry: f32) {
    if !(rx > 0.0 && ry > 0.0) {
        return;
    }
    let (kx, ky) = (rx * KAPPA, ry * KAPPA);
    path.move_to(cx + rx, cy);
    path.cubic_to(cx + rx, cy + ky, cx + kx, cy + ry, cx, cy + ry);
    path.cubic_to(cx - kx, cy + ry, cx - rx, cy + ky, cx - rx, cy);
    path.cubic_to(cx - rx, cy - ky, cx - kx, cy - ry, cx, cy - ry);
    path.cubic_to(cx + kx, cy - ry, cx + rx, cy - ky, cx + rx, cy);
    path.close();
}

/// The bounds x y w h of all the shapes; a text counts as its origin.
fn extent(shapes: &[(Shape, Style)]) -> Option<[f32; 4]> {
    let mut all = Bounds::default();
    for (shape, style) in shapes {
        match shape {
            Shape::Path(path, _) => all.path(path, &style.matrix),
            Shape::Text(t) => all.add(style.matrix.apply(t.x, t.y)),
        }
    }
    all.rect()
}

/// The tight bounds x y w h of a path's points through `m`.
fn bounds(path: &Path, m: &Matrix) -> Option<[f32; 4]> {
    let mut b = Bounds::default();
    b.path(path, m);
    b.rect()
}

#[derive(Default)]
struct Bounds(Option<[f32; 4]>);

impl Bounds {
    fn add(&mut self, (x, y): (f32, f32)) {
        let [x0, y0, x1, y1] = self.0.unwrap_or([x, y, x, y]);
        self.0 = Some([x0.min(x), y0.min(y), x1.max(x), y1.max(y)]);
    }

    fn rect(self) -> Option<[f32; 4]> {
        let [x0, y0, x1, y1] = self.0?;
        Some([x0, y0, x1 - x0, y1 - y0]).filter(|r| r.iter().all(|v| v.is_finite()))
    }

    fn path(&mut self, path: &Path, m: &Matrix) {
        let mut from = (0.0, 0.0);
        for (verb, p) in path.segments() {
            let at = |i: usize| m.apply(p[i], p[i + 1]);
            let end = match verb {
                PathVerb::Move | PathVerb::Line => at(0),
                PathVerb::Quad => {
                    let (c, end) = (at(0), at(2));
                    // As the cubic it is.
                    let arm = |a: (f32, f32)| (a.0 + (c.0 - a.0) * 2.0 / 3.0, a.1 + (c.1 - a.1) * 2.0 / 3.0);
                    self.turns([from, arm(from), arm(end), end]);
                    end
                }
                PathVerb::Cubic => {
                    let end = at(4);
                    self.turns([from, at(0), at(2), end]);
                    end
                }
                // The next verb, if any, is a MOVE: the markup's paths are made so.
                PathVerb::Close => continue,
            };
            self.add(end);
            from = end;
        }
    }

    /// The points where a cubic turns back in x or in y.
    fn turns(&mut self, p: [(f32, f32); 4]) {
        let (xs, ys) = (p.map(|p| f64::from(p.0)), p.map(|p| f64::from(p.1)));
        for [v0, v1, v2, v3] in [xs, ys] {
            // The derivative / 3 = a t² + b t + c.
            let (a, b, c) = (v3 - 3.0 * v2 + 3.0 * v1 - v0, 2.0 * (v2 - 2.0 * v1 + v0), v1 - v0);
            // This form of the two roots holds as a goes to 0 too. No real root = NaN, in no range.
            let q = -0.5 * (b + (b * b - 4.0 * a * c).sqrt().copysign(b));
            for t in [q / a, c / q] {
                if t > 0.0 && t < 1.0 {
                    let u = 1.0 - t;
                    let at = |v: [f64; 4]| (u * u * u * v[0] + 3.0 * u * u * t * v[1] + 3.0 * u * t * t * v[2] + t * t * t * v[3]) as f32;
                    self.add((at(xs), at(ys)));
                }
            }
        }
    }
}
