//! The opcode stream (spec/ops.h) → the draw list: Canvas2D's state machine, run once.

use crate::geometry;
use crate::list::DrawList;
use crate::path::Path;
use crate::spec::{FillRule, Gradient as GradientKind, LineCap, LineJoin, Op, TextAlign, TextBaseline};
use crate::types::{Color, Font, Matrix, Paint, Stop, Stroke, TextRun, dashes};

/// Replaces `out` with the drawing of `cmd`, whose string operands are indexes into `refs` (a missing
/// one is ""). `size` is the surface's in device px, `scale` the device px per unit. Returns the number of ops consumed: the stream ends
/// at the first unknown or truncated op, and what came before it is drawn.
pub fn interpret<S: AsRef<str>>(cmd: &[f32], refs: &[S], size: [i32; 2], scale: f32, out: &mut DrawList) -> usize {
    out.clear();
    let scale = if scale > 0.0 { scale } else { 1.0 };
    let base = Matrix::scaling(scale, scale);
    let mut it = Interpreter {
        refs,
        out,
        size: size.map(|v| v as f32),
        base,
        st: State {
            ctm: base,
            fill: Paint::Color(Color::BLACK),
            stroke: Paint::Color(Color::BLACK),
            stroke_style: Stroke::default(),
            font: Font::default(),
            align: TextAlign::Start,
            baseline: TextBaseline::Alphabetic,
            letter_spacing: 0.0,
            alpha: 1.0,
        },
        stack: Vec::new(),
        painter_ctm: Matrix::IDENTITY,
        path: Path::default(),
        path_space: PathSpace::User(base),
        scratch: Path::default(),
    };
    let mut rest = cmd;
    let mut ops = 0;
    while let Some((op, args, tail)) = next_op(rest) {
        it.exec(op, args);
        rest = tail;
        ops += 1;
    }
    // A list never ends inside a save.
    for _ in 0..it.stack.len() {
        it.out.restore();
    }
    ops
}

/// The next op with its operands, the repeated groups included.
fn next_op(words: &[f32]) -> Option<(Op, &[f32], &[f32])> {
    let (&id, rest) = words.split_first()?;
    let op = Op::from_word(id)?;
    let (fixed, group) = op.layout();
    let mut len = fixed;
    if group > 0 {
        let count = *rest.get(fixed - 1)?;
        if !(count >= 0.0) {
            return None;
        }
        len = (count as usize).checked_mul(group)?.checked_add(fixed)?;
    }
    let (args, tail) = rest.split_at_checked(len)?;
    Some((op, args, tail))
}

#[derive(Clone)]
struct State {
    ctm: Matrix,
    fill: Paint,
    stroke: Paint,
    stroke_style: Stroke,
    font: Font,
    align: TextAlign,
    baseline: TextBaseline,
    letter_spacing: f32,
    alpha: f32,
}

/// The space the current path's points are in. Canvas2D transforms each point by the CTM of its
/// call: while that stays one matrix the points are kept as authored (a native stroke is crisp, the
/// numbers are the app's), and from the first change on they are device px.
#[derive(Clone, Copy)]
enum PathSpace {
    User(Matrix),
    Device,
}

struct Interpreter<'a, S> {
    refs: &'a [S],
    out: &'a mut DrawList,
    /// The surface's, device px.
    size: [f32; 2],
    /// The device scale, which the app never sees: SET_TRANSFORM and RESET_TRANSFORM start from it.
    base: Matrix,
    st: State,
    /// Each saved state with the painter's transform at that time.
    stack: Vec<(State, Matrix)>,
    /// The transform the painter has: SET_TRANSFORM goes out only when a command needs another.
    painter_ctm: Matrix,
    path: Path,
    path_space: PathSpace,
    scratch: Path,
}

impl<S: AsRef<str>> Interpreter<'_, S> {
    fn string(&self, word: f32) -> &str {
        if word >= 0.0 { self.refs.get(word as usize).map_or("", |s| s.as_ref()) } else { "" }
    }

    fn sync(&mut self) {
        self.sync_to(self.st.ctm);
    }

    fn sync_to(&mut self, m: Matrix) {
        if self.painter_ctm != m {
            self.out.set_transform(&m);
            self.painter_ctm = m;
        }
    }

    /// An upright image goes out in device px, and a 1:1 copy on whole ones: the painter then has
    /// nothing to resample, so a canvas that redraws its own snapshot stays as sharp as it was.
    fn draw_image(&mut self, surface: i32, src: [f32; 4], dst: [f32; 4]) {
        let (src, dst) = match device_rect(&self.st.ctm, dst) {
            Some(rect) => {
                self.sync_to(Matrix::IDENTITY);
                copy_rects(src, rect, self.size).unwrap_or((src, rect))
            }
            None => {
                self.sync();
                (src, dst)
            }
        };
        self.out.draw_image(surface, src, dst, self.st.alpha);
    }

    // ---- the current path ----

    /// Adds verbs authored in the current user space; `verbs` sees the current point in that space.
    fn add(&mut self, verbs: impl FnOnce(&mut Path)) {
        let ctm = self.st.ctm;
        if self.path.is_empty() {
            self.path_space = PathSpace::User(ctm);
        }
        if let PathSpace::User(m) = self.path_space {
            if m == ctm {
                return verbs(&mut self.path);
            }
            self.path.transform(&m);
            self.path_space = PathSpace::Device;
        }
        let current = self.path.current().and_then(|(x, y)| Some(ctm.invert()?.apply(x, y)));
        self.scratch.begin_at(current);
        verbs(&mut self.scratch);
        self.path.append(&self.scratch, &ctm);
    }

    /// Emits a command of the current path, with the transform that takes its points to the current
    /// user space (None = they are there). Nothing for an empty path or a singular transform.
    fn with_path(&mut self, emit: impl FnOnce(&mut DrawList, &State, &Path, Option<&Matrix>)) {
        if self.path.is_empty() {
            return;
        }
        let Some(inverse) = self.st.ctm.invert() else { return };
        let to_user = match self.path_space {
            PathSpace::User(m) if m == self.st.ctm => None,
            PathSpace::User(m) => Some(inverse.mul(&m)),
            PathSpace::Device => Some(inverse),
        };
        self.sync();
        emit(self.out, &self.st, &self.path, to_user.as_ref());
    }

    /// A rectangle drawn apart from the current path.
    fn with_rect(&mut self, a: &[f32], emit: impl FnOnce(&mut DrawList, &State, &Path)) {
        self.sync();
        self.scratch.clear();
        geometry::rect(&mut self.scratch, array(a));
        emit(self.out, &self.st, &self.scratch);
    }

    // ---- paints and text ----

    /// kind x0 y0 x1 y1 r0 r1 n (offset color)*. A stop of no valid color is skipped (Canvas2D throws).
    fn gradient(&self, a: &[f32]) -> Paint {
        let stops = a[8..].as_chunks::<2>().0.iter().filter_map(|s| Some(Stop { offset: s[0], color: Color::parse(self.string(s[1]))? })).collect();
        match GradientKind::from_word(a[0]) {
            Some(GradientKind::Radial) => Paint::radial(a[1], a[2], a[5], a[3], a[4], a[6], stops),
            _ => Paint::linear(a[1], a[2], a[3], a[4], stops),
        }
    }

    /// text x y maxWidth
    fn with_text(&mut self, a: &[f32], emit: impl FnOnce(&mut DrawList, &State, &TextRun)) {
        if self.string(a[0]).is_empty() {
            return;
        }
        self.sync();
        let st = &self.st;
        let run = TextRun {
            text: self.refs[a[0] as usize].as_ref(),
            x: a[1],
            y: a[2],
            max_width: if a[3] > 0.0 { a[3] } else { 0.0 },
            font: &st.font,
            align: st.align,
            baseline: st.baseline,
            letter_spacing: st.letter_spacing,
        };
        emit(self.out, st, &run);
    }

    // An operand Canvas2D would ignore leaves the state as it is.
    fn exec(&mut self, op: Op, a: &[f32]) {
        match op {
            Op::Save => {
                self.stack.push((self.st.clone(), self.painter_ctm));
                self.out.save();
            }
            Op::Restore => {
                if let Some((st, painter_ctm)) = self.stack.pop() {
                    self.st = st;
                    self.painter_ctm = painter_ctm;
                    self.out.restore();
                }
            }
            Op::Translate => self.st.ctm = self.st.ctm.mul(&Matrix::translation(a[0], a[1])),
            Op::Scale => self.st.ctm = self.st.ctm.mul(&Matrix::scaling(a[0], a[1])),
            Op::Rotate => self.st.ctm = self.st.ctm.mul(&Matrix::rotation(a[0])),
            Op::Transform => self.st.ctm = self.st.ctm.mul(&Matrix::from_words(a)),
            Op::SetTransform => self.st.ctm = self.base.mul(&Matrix::from_words(a)),
            Op::ResetTransform => self.st.ctm = self.base,

            Op::GlobalAlpha => set(&mut self.st.alpha, (0.0..=1.0).contains(&a[0]).then_some(a[0])),
            Op::FillStyle => {
                let color = Color::parse(self.string(a[0])).map(Paint::Color);
                set(&mut self.st.fill, color);
            }
            Op::StrokeStyle => {
                let color = Color::parse(self.string(a[0])).map(Paint::Color);
                set(&mut self.st.stroke, color);
            }
            Op::FillGradient => self.st.fill = self.gradient(a),
            Op::StrokeGradient => self.st.stroke = self.gradient(a),
            Op::LineWidth => set(&mut self.st.stroke_style.width, positive(a[0])),
            Op::LineJoin => set(&mut self.st.stroke_style.join, LineJoin::from_word(a[0])),
            Op::LineCap => set(&mut self.st.stroke_style.cap, LineCap::from_word(a[0])),
            Op::MiterLimit => set(&mut self.st.stroke_style.miter_limit, positive(a[0])),
            Op::LineDash => {
                if a[1..].iter().all(|d| *d >= 0.0 && d.is_finite()) {
                    self.st.stroke_style.dash = dashes(&a[1..]);
                }
            }
            Op::LineDashOffset => set(&mut self.st.stroke_style.dash_offset, finite(a[0])),
            Op::Font => self.st.font = Font::parse(self.string(a[0])),
            Op::TextAlign => set(&mut self.st.align, TextAlign::from_word(a[0])),
            Op::TextBaseline => set(&mut self.st.baseline, TextBaseline::from_word(a[0])),
            Op::LetterSpacing => set(&mut self.st.letter_spacing, finite(a[0])),

            Op::PathBegin => self.path.clear(),
            Op::PathClose => self.path.close(),
            Op::MoveTo => self.add(|p| p.move_to(a[0], a[1])),
            Op::LineTo => self.add(|p| p.line_to(a[0], a[1])),
            Op::QuadraticTo => self.add(|p| p.quad_to(a[0], a[1], a[2], a[3])),
            Op::BezierTo => self.add(|p| p.cubic_to(a[0], a[1], a[2], a[3], a[4], a[5])),
            Op::Arc => self.add(|p| geometry::ellipse(p, [a[0], a[1], a[2], a[2], 0.0, a[3], a[4]], a[5] != 0.0)),
            Op::ArcTo => self.add(|p| geometry::arc_to(p, array(a))),
            Op::Ellipse => self.add(|p| geometry::ellipse(p, array(a), a[7] != 0.0)),
            Op::Rect => self.add(|p| geometry::rect(p, array(a))),
            Op::RoundRect => self.add(|p| {
                let r = a[4].min(a[2].abs() / 2.0).min(a[3].abs() / 2.0);
                geometry::round_rect(p, array(a), r, r)
            }),

            Op::Fill => self.with_path(|out, st, path, m| out.fill_path(rule(a[0]), &st.fill, st.alpha, path, m)),
            Op::Stroke => self.with_path(|out, st, path, m| out.stroke_path(&st.stroke_style, &st.stroke, st.alpha, path, m)),
            Op::Clip => self.with_path(|out, _, path, m| out.clip(rule(a[0]), path, m)),

            Op::FillRect => self.with_rect(a, |out, st, path| out.fill_path(FillRule::Nonzero, &st.fill, st.alpha, path, None)),
            Op::StrokeRect => self.with_rect(a, |out, st, path| out.stroke_path(&st.stroke_style, &st.stroke, st.alpha, path, None)),
            Op::ClearRect => {
                self.sync();
                self.out.clear_rect(array(a));
            }
            Op::FillText => self.with_text(a, |out, st, run| out.fill_text(run, &st.fill, st.alpha)),
            Op::StrokeText => self.with_text(a, |out, st, run| out.stroke_text(run, &st.stroke_style, &st.stroke, st.alpha)),
            Op::DrawImage => {
                if a[0] >= 1.0 && a[3] > 0.0 && a[4] > 0.0 {
                    self.draw_image(a[0] as i32, array(&a[1..]), array(&a[5..]));
                }
            }
        }
    }
}

/// `rect` (x y w h) through `m`; None when it comes out turned, skewed, flipped or not finite.
fn device_rect(m: &Matrix, [x, y, w, h]: [f32; 4]) -> Option<[f32; 4]> {
    let upright = m.b == 0.0 && m.c == 0.0 && m.a > 0.0 && m.d > 0.0 && w > 0.0 && h > 0.0;
    let rect = [m.a * x + m.e, m.d * y + m.f, m.a * w, m.d * h];
    (upright && rect.iter().all(|v| v.is_finite())).then_some(rect)
}

/// Both rects on whole px when the blit is a 1:1 copy; None for any other. It is one when the sizes
/// agree but for rounding, and when an image of the surface's size goes over the whole surface: a canvas
/// of 392.73 units at 2 has 785 px, so its own snapshot, drawn back at its size in units, asks for 785.45.
fn copy_rects(src: [f32; 4], dst: [f32; 4], [w, h]: [f32; 2]) -> Option<([f32; 4], [f32; 4])> {
    const EPS: f32 = 1.0 / 64.0;
    let near = |a: f32, b: f32, eps: f32| (a - b).abs() <= eps;
    let surface = [0.0, 0.0, w, h];
    if src == surface && near(dst[0], 0.0, EPS) && near(dst[1], 0.0, EPS) && near(dst[2], w, 0.5 + EPS) && near(dst[3], h, 0.5 + EPS) {
        return Some((surface, surface));
    }
    let (s, d) = (src.map(f32::round), dst.map(f32::round));
    let whole = |v: [f32; 4], r: [f32; 4]| v.iter().zip(r).all(|(v, r)| near(*v, r, EPS));
    (whole(src, s) && whole(dst, d) && s[2..] == d[2..]).then_some((s, d))
}

/// The first N operands.
fn array<const N: usize>(a: &[f32]) -> [f32; N] {
    core::array::from_fn(|i| a[i])
}

fn set<T>(slot: &mut T, value: Option<T>) {
    if let Some(v) = value {
        *slot = v;
    }
}

fn positive(v: f32) -> Option<f32> {
    (v > 0.0 && v.is_finite()).then_some(v)
}

fn finite(v: f32) -> Option<f32> {
    v.is_finite().then_some(v)
}

fn rule(word: f32) -> FillRule {
    FillRule::from_word(word).unwrap_or(FillRule::Nonzero)
}
