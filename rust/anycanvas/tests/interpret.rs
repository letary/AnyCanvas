//! The core's dangerous invariants: hostile streams and lists never panic, the font shorthand, the
//! interpreter's transform / path / gradient semantics, the JSON of a list.

use std::ffi::{CStr, CString};

use anycanvas::spec::{Draw, Op, TextAlign, TextBaseline};
use anycanvas::{Color, DrawList, Font, Matrix, Paint, Stop, Stroke, TextRun, interpret, json};
use serde_json::Value;

fn op(o: Op) -> f32 {
    o as u8 as f32
}

fn run(cmd: &[f32], refs: &[&str], scale: f32) -> DrawList {
    let mut l = DrawList::new();
    interpret(cmd, refs, [0, 0], scale, &mut l);
    l
}

/// The commands of a list, read back from its JSON.
fn commands(l: &DrawList) -> Vec<Value> {
    serde_json::from_str::<Value>(&l.to_json()).expect("the dump is JSON").as_array().unwrap().clone()
}

fn count(l: &DrawList, cmd: Draw) -> usize {
    commands(l).iter().filter(|c| c["cmd"] == cmd.name()).count()
}

/// The path of the first command that has one.
fn first_path(l: &DrawList) -> Vec<Value> {
    commands(l).into_iter().find_map(|c| c["path"].as_array().cloned()).expect("a path command")
}

/// The last point of a path, from its last verb with coordinates.
fn end_point(path: &[Value]) -> (f64, f64) {
    let v = path.iter().rev().find_map(|s| s.as_array().filter(|s| s.len() > 1)).unwrap();
    (v[v.len() - 2].as_f64().unwrap(), v[v.len() - 1].as_f64().unwrap())
}

fn near(a: f64, b: f64, eps: f64) -> bool {
    (a - b).abs() <= eps
}

// ---- fonts ----

#[test]
fn fonts() {
    let f = Font::parse("bold 24px Inter");
    assert_eq!((f.size, f.weight, f.italic, &*f.family), (24.0, 700, false, "Inter"));
    let f = Font::parse("italic 500 16px \"Open Sans\", sans-serif");
    assert_eq!((f.size, f.weight, f.italic, &*f.family), (16.0, 500, true, "Open Sans"));
    let f = Font::parse("italic 700 18px \"Roboto Mono\", monospace");
    assert_eq!((f.size, f.weight, f.italic, &*f.family), (18.0, 700, true, "Roboto Mono"));
    let f = Font::parse("12pt serif");
    assert!(near(f.size.into(), 16.0, 1e-4));
    assert_eq!(&*f.family, "serif");
    assert_eq!(Font::parse("10px sans-serif"), Font::default());
    assert_eq!(Font::parse(""), Font::default());
    assert_eq!(Font::parse("   "), Font::default());
    let f = Font::parse("Inter");
    assert_eq!((&*f.family, f.size), ("Inter", 10.0));
    let f = Font::parse("normal normal 700 13px/1.5 Roboto Mono, monospace");
    assert_eq!((f.size, f.weight, &*f.family), (13.0, 700, "Roboto Mono"));
}

#[test]
fn font_units_and_keywords() {
    let size = |css| Font::parse(css).size;
    assert_eq!(size("2em x"), 32.0);
    assert_eq!(size("1.5rem x"), 24.0);
    assert_eq!(size("50% x"), 8.0);
    assert_eq!(size("16PX x"), 16.0);
    assert_eq!(size("16px/20px x"), 16.0);
    assert_eq!(size("16/20 x"), 16.0);
    assert_eq!(size(".5e1px x"), 5.0);
    let f = Font::parse("Oblique LIGHTER small-caps 16px x");
    assert_eq!((f.italic, f.weight), (true, 300));
    assert_eq!(Font::parse("bolder 1px x").weight, 700);
    // A number with no unit is a weight (1..=1000), any other unit begins the family.
    assert_eq!(Font::parse("1000 12px x").weight, 1000);
    let f = Font::parse("bold 3D Font");
    assert_eq!((f.weight, f.size, &*f.family), (700, 10.0, "3D Font"));
    // Whitespace runs in a family collapse; quotes go.
    assert_eq!(&*Font::parse("16px  Times \t New   Roman ,serif").family, "Times New Roman");
    assert_eq!(&*Font::parse("16px Foo 'Bar'").family, "Foo Bar");
    // An empty first family keeps the default.
    assert_eq!(&*Font::parse("16px , serif").family, "sans-serif");
}

#[test]
fn font_quoted_comma_stays_whole() {
    assert_eq!(&*Font::parse("16px \"Foo, Bar\", serif").family, "Foo, Bar");
    assert_eq!(&*Font::parse("16px 'A,B'").family, "A,B");
    // An unterminated quote runs to the end.
    assert_eq!(&*Font::parse("16px \"Foo, Bar").family, "Foo, Bar");
}

#[test]
fn font_bad_sizes_are_ignored() {
    for css in ["1e39px Arial", "99999999999999999999999999999999999999999px Arial", "0px Arial", "-5px Arial", "nan Arial"] {
        let f = Font::parse(css);
        assert_eq!(f.size, 10.0, "{css}");
        assert!(f.size.is_finite());
    }
    assert_eq!(&*Font::parse("1e39px Arial").family, "Arial");
    assert_eq!(&*Font::parse("inferno").family, "inferno");
    // Not a number: the family.
    for css in ["+ x", ". x", "- x", "e5 x"] {
        assert_eq!(Font::parse(css).size, 10.0, "{css}");
    }
}

#[test]
fn font_op_reaches_the_text() {
    let l = run(&[op(Op::Font), 0.0, op(Op::FillText), 1.0, 0.0, 0.0, 0.0], &["italic 600 20px 'A, B'", "hi"], 1.0);
    assert!(l.to_json().contains("\"font\":{\"family\":\"A, B\",\"size\":20,\"weight\":600,\"italic\":true}"));
}

// ---- matrix ----

#[test]
fn matrix() {
    let t = Matrix::translation(10.0, 20.0).mul(&Matrix::scaling(2.0, 3.0));
    let (x, y) = t.apply(1.0, 1.0);
    assert!(near(x.into(), 12.0, 1e-6) && near(y.into(), 23.0, 1e-6));
    let (x, y) = t.invert().unwrap().apply(x, y);
    assert!(near(x.into(), 1.0, 1e-5) && near(y.into(), 1.0, 1e-5));
    assert!(Matrix::scaling(0.0, 1.0).invert().is_none());
    assert!(Matrix::scaling(f32::NAN, 1.0).invert().is_none());
}

// ---- geometry, through the interpreter ----

#[test]
fn full_circle_is_four_cubics() {
    let tau = std::f32::consts::TAU;
    let l = run(&[op(Op::Arc), 0.0, 0.0, 10.0, 0.0, tau, 0.0, op(Op::Stroke)], &[], 1.0);
    let path = first_path(&l);
    assert_eq!(path.iter().filter(|s| s[0] == "C").count(), 4);
    let (x, y) = end_point(&path);
    assert!(near(x, 10.0, 1e-4) && near(y, 0.0, 1e-4), "{x} {y}");
}

#[test]
fn arc_to() {
    // From (0,0) via the corner (10,0) to (10,10), r = 5: a line to the tangent (5,0), a quarter arc to (10,5).
    let l = run(&[op(Op::MoveTo), 0.0, 0.0, op(Op::ArcTo), 10.0, 0.0, 10.0, 10.0, 5.0, op(Op::Stroke)], &[], 1.0);
    let path = first_path(&l);
    assert_eq!(path[1][0], "L");
    assert!(near(path[1][1].as_f64().unwrap(), 5.0, 1e-4) && near(path[1][2].as_f64().unwrap(), 0.0, 1e-4));
    let (x, y) = end_point(&path);
    assert!(near(x, 10.0, 1e-4) && near(y, 5.0, 1e-4), "{x} {y}");
    // With no current point it only moves.
    let l = run(&[op(Op::ArcTo), 3.0, 4.0, 10.0, 10.0, 5.0, op(Op::LineTo), 5.0, 5.0, op(Op::Stroke)], &[], 1.0);
    assert_eq!(first_path(&l), serde_json::json!([["M", 3, 4], ["L", 5, 5]]).as_array().unwrap().clone());
}

#[test]
fn round_rect_clamps_its_radius() {
    let l = run(&[op(Op::RoundRect), 0.0, 0.0, 100.0, 50.0, 1000.0, op(Op::Fill), 0.0], &[], 1.0);
    let path = first_path(&l);
    assert_eq!(path[0], serde_json::json!(["M", 25, 0]));
    assert_eq!(path.last().unwrap(), &serde_json::json!(["Z"]));
}

#[test]
fn negative_radii_draw_nothing() {
    let l = run(&[op(Op::Arc), 0.0, 0.0, -1.0, 0.0, 1.0, 0.0, op(Op::Ellipse), 0.0, 0.0, 1.0, -1.0, 0.0, 0.0, 1.0, 0.0, op(Op::Fill), 0.0], &[], 1.0);
    assert!(l.words().is_empty());
}

// ---- the interpreter ----

#[test]
fn fill_rect_at_a_scale() {
    // fillRect at scale 2 → SET_TRANSFORM(2,0,0,2,0,0) + a FILL_PATH in user units.
    let l = run(&[op(Op::FillStyle), 0.0, op(Op::FillRect), 1.0, 2.0, 3.0, 4.0], &["#f00"], 2.0);
    assert_eq!((count(&l, Draw::SetTransform), count(&l, Draw::FillPath)), (1, 1));
    let json = l.to_json();
    assert!(json.contains("\"matrix\":[2,0,0,2,0,0]"));
    assert!(json.contains("\"color\":[1,0,0,1]"));
    assert!(json.contains("[[\"M\",1,2],[\"L\",4,2],[\"L\",4,6],[\"L\",1,6],[\"Z\"]]"));
    // A scale that is no scale is 1: no transform at all.
    for scale in [0.0, -2.0, f32::NAN] {
        assert_eq!(count(&run(&[op(Op::FillRect), 0.0, 0.0, 1.0, 1.0], &[], scale), Draw::SetTransform), 0);
    }
}

#[test]
fn invalid_styles_keep_the_previous_ones() {
    let l = run(&[op(Op::FillStyle), 0.0, op(Op::FillStyle), 1.0, op(Op::FillRect), 0.0, 0.0, 1.0, 1.0], &["#0f0", "bogus"], 1.0);
    assert!(l.to_json().contains("\"color\":[0,1,0,1]"));
    let l = run(
        &[
            op(Op::GlobalAlpha), 0.5, op(Op::GlobalAlpha), 2.0, op(Op::GlobalAlpha), f32::NAN,
            op(Op::LineWidth), 3.0, op(Op::LineWidth), -1.0, op(Op::LineWidth), f32::INFINITY,
            op(Op::LineJoin), 9.0, op(Op::LineCap), -1.0, op(Op::MiterLimit), 0.0,
            op(Op::LineDash), 2.0, 1.0, -1.0, op(Op::LineDashOffset), f32::NAN,
            op(Op::StrokeRect), 0.0, 0.0, 1.0, 1.0,
        ],
        &[],
        1.0,
    );
    let json = l.to_json();
    assert!(json.contains("\"alpha\":0.5"));
    assert!(json.contains("\"stroke\":{\"width\":3,\"join\":\"miter\",\"cap\":\"butt\",\"miterLimit\":10,\"dashOffset\":0,\"dash\":[]}"));
}

#[test]
fn empty_paths_and_texts_draw_nothing() {
    let l = run(&[op(Op::PathBegin), op(Op::Fill), 0.0, op(Op::Stroke), op(Op::Clip), 0.0, op(Op::FillText), 0.0, 1.0, 1.0, 0.0], &[""], 1.0);
    assert!(l.words().is_empty());
}

#[test]
fn text_state() {
    let l = run(
        &[
            op(Op::TextAlign), TextAlign::Center as u8 as f32, op(Op::TextAlign), 99.0,
            op(Op::TextBaseline), TextBaseline::Middle as u8 as f32, op(Op::LetterSpacing), 2.0,
            op(Op::FillText), 0.0, 1.0, 2.0, -5.0,
        ],
        &["a"],
        1.0,
    );
    assert!(l.to_json().contains(
        "\"text\":\"a\",\"x\":1,\"y\":2,\"maxWidth\":0,\"font\":{\"family\":\"sans-serif\",\"size\":10,\"weight\":400,\"italic\":false},\"align\":\"center\",\"baseline\":\"middle\",\"letterSpacing\":2"
    ));
}

#[test]
fn transforms_and_saves() {
    // save / translate / fillRect / restore / fillRect: two transforms, balanced saves.
    let l = run(&[op(Op::Save), op(Op::Translate), 10.0, 0.0, op(Op::FillRect), 0.0, 0.0, 1.0, 1.0, op(Op::Restore), op(Op::FillRect), 0.0, 0.0, 1.0, 1.0], &[], 1.0);
    assert_eq!((count(&l, Draw::Save), count(&l, Draw::Restore)), (1, 1));
    // Identity after the restore is what the painter already has.
    assert_eq!(count(&l, Draw::SetTransform), 1);
    assert!(l.to_json().contains("\"matrix\":[1,0,0,1,10,0]"));

    // A singular transform draws nothing.
    let l = run(&[op(Op::Scale), 0.0, 0.0, op(Op::PathBegin), op(Op::Rect), 0.0, 0.0, 10.0, 10.0, op(Op::Fill), 0.0], &[], 1.0);
    assert_eq!(count(&l, Draw::FillPath), 0);

    // Unbalanced saves are closed for the painter; extra restores are ignored.
    let l = run(&[op(Op::Save), op(Op::Save), op(Op::FillRect), 0.0, 0.0, 1.0, 1.0], &[], 1.0);
    assert_eq!((count(&l, Draw::Save), count(&l, Draw::Restore)), (2, 2));
    let l = run(&[op(Op::Restore), op(Op::Restore), op(Op::FillRect), 0.0, 0.0, 1.0, 1.0], &[], 1.0);
    assert_eq!((count(&l, Draw::Restore), count(&l, Draw::FillPath)), (0, 1));

    // SET_TRANSFORM and RESET_TRANSFORM start from the device scale.
    let l = run(&[op(Op::SetTransform), 1.0, 0.0, 0.0, 1.0, 5.0, 0.0, op(Op::FillRect), 0.0, 0.0, 1.0, 1.0, op(Op::ResetTransform), op(Op::FillRect), 0.0, 0.0, 1.0, 1.0], &[], 2.0);
    let json = l.to_json();
    assert!(json.contains("\"matrix\":[2,0,0,2,10,0]") && json.contains("\"matrix\":[2,0,0,2,0,0]"));
}

// ---- path semantics ----

fn path_json(cmd: &[f32]) -> String {
    serde_json::to_string(&first_path(&run(cmd, &[], 1.0))).unwrap()
}

#[test]
fn a_path_keeps_the_space_it_was_built_in() {
    // Built before a scale, filled after it: the fill carries the new transform, the path is mapped back.
    let l = run(&[op(Op::PathBegin), op(Op::Rect), 0.0, 0.0, 10.0, 10.0, op(Op::Scale), 2.0, 2.0, op(Op::Fill), 0.0], &[], 1.0);
    let json = l.to_json();
    assert!(json.contains("\"matrix\":[2,0,0,2,0,0]"));
    assert!(json.contains("[[\"M\",0,0],[\"L\",5,0],[\"L\",5,5],[\"L\",0,5],[\"Z\"]]"));
    // Points of two transforms in one path: each one where its call put it.
    assert_eq!(path_json(&[op(Op::MoveTo), 0.0, 0.0, op(Op::Scale), 2.0, 2.0, op(Op::LineTo), 5.0, 5.0, op(Op::Scale), 0.5, 0.5, op(Op::Stroke)]), r#"[["M",0,0],["L",10,10]]"#);
}

#[test]
fn path_building() {
    // A line with no current point moves.
    assert_eq!(path_json(&[op(Op::LineTo), 3.0, 3.0, op(Op::LineTo), 5.0, 5.0, op(Op::Stroke)]), r#"[["M",3,3],["L",5,5]]"#);
    // A second close adds nothing.
    assert_eq!(path_json(&[op(Op::MoveTo), 1.0, 1.0, op(Op::LineTo), 2.0, 2.0, op(Op::PathClose), op(Op::PathClose), op(Op::Stroke)]), r#"[["M",1,1],["L",2,2],["Z"]]"#);
    // A close with no subpath adds nothing.
    let l = run(&[op(Op::PathClose), op(Op::Fill), 0.0], &[], 1.0);
    assert!(l.words().is_empty());
    // Rectangles drawn apart leave the current path alone; a clip keeps it.
    let l = run(&[op(Op::MoveTo), 0.0, 0.0, op(Op::LineTo), 1.0, 1.0, op(Op::FillRect), 5.0, 5.0, 1.0, 1.0, op(Op::Clip), 1.0, op(Op::Stroke)], &[], 1.0);
    let cmds = commands(&l);
    assert_eq!(cmds.len(), 3);
    assert_eq!(cmds[1]["rule"], "evenodd");
    assert_eq!(cmds[1]["path"], cmds[2]["path"]);
    assert_eq!(cmds[2]["path"], serde_json::json!([["M", 0, 0], ["L", 1, 1]]));
}

#[test]
fn close_after_a_coordinate_equal_to_the_close_verb() {
    // 4.0 is the CLOSE verb's word: a subpath ending on it must still close (the C++ core lost it).
    assert_eq!(path_json(&[op(Op::MoveTo), 0.0, 0.0, op(Op::LineTo), 4.0, 4.0, op(Op::PathClose), op(Op::Fill), 0.0]), r#"[["M",0,0],["L",4,4],["Z"]]"#);
    // The same in device space (two transforms in one path, the last device coordinate 4).
    let l = run(&[op(Op::MoveTo), 0.0, 0.0, op(Op::Translate), 1.0, 0.0, op(Op::LineTo), 3.0, 4.0, op(Op::PathClose), op(Op::ResetTransform), op(Op::Fill), 0.0], &[], 1.0);
    assert_eq!(serde_json::to_string(&first_path(&l)).unwrap(), r#"[["M",0,0],["L",4,4],["Z"]]"#);
}

// ---- gradients and dashes ----

#[test]
fn gradients_and_dashes() {
    // A linear gradient with two stops; an odd dash list doubles.
    let l = run(
        &[
            op(Op::FillGradient), 0.0, 0.0, 0.0, 100.0, 0.0, 0.0, 0.0, 2.0, 0.0, 0.0, 1.0, 1.0,
            op(Op::LineDash), 3.0, 1.0, 2.0, 3.0, op(Op::FillRect), 0.0, 0.0, 1.0, 1.0,
            op(Op::PathBegin), op(Op::MoveTo), 0.0, 0.0, op(Op::LineTo), 5.0, 5.0, op(Op::Stroke),
        ],
        &["#000", "#fff"],
        1.0,
    );
    let json = l.to_json();
    assert!(json.contains("\"kind\":\"linear\""));
    // (0,0)→(100,0): a = dx, and the perpendicular made a similarity.
    assert!(json.contains("\"matrix\":[100,0,0,100,0,0]"));
    assert!(json.contains("\"stops\":[{\"offset\":0,\"color\":[0,0,0,1]},{\"offset\":1,\"color\":[1,1,1,1]}]"));
    assert!(json.contains("\"dash\":[1,2,3,1,2,3]"));
    // An all-zero dash list is solid.
    let l = run(&[op(Op::LineDash), 2.0, 0.0, 0.0, op(Op::StrokeRect), 0.0, 0.0, 1.0, 1.0], &[], 1.0);
    assert!(l.to_json().contains("\"dash\":[]"));
}

#[test]
fn transparent_stops_take_their_neighbours_color() {
    let l = run(&[op(Op::FillGradient), 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 2.0, 0.0, 0.0, 1.0, 1.0, op(Op::FillRect), 0.0, 0.0, 1.0, 1.0], &["yellow", "transparent"], 1.0);
    assert!(l.to_json().contains("\"stops\":[{\"offset\":0,\"color\":[1,1,0,1]},{\"offset\":1,\"color\":[1,1,0,0]}]"));
    // Between two different colors it splits into two coincident stops.
    let l = run(&[op(Op::FillGradient), 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 3.0, 0.0, 0.0, 0.5, 1.0, 1.0, 2.0, op(Op::FillRect), 0.0, 0.0, 1.0, 1.0], &["red", "transparent", "blue"], 1.0);
    assert!(l.to_json().contains(
        "\"stops\":[{\"offset\":0,\"color\":[1,0,0,1]},{\"offset\":0.5,\"color\":[1,0,0,0]},{\"offset\":0.5,\"color\":[0,0,1,0]},{\"offset\":1,\"color\":[0,0,1,1]}]"
    ));
}

#[test]
fn gradient_stops_normalize() {
    // One stop is a color.
    let l = run(&[op(Op::FillGradient), 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.5, 0.0, op(Op::FillRect), 0.0, 0.0, 1.0, 1.0], &["#00f"], 1.0);
    assert!(l.to_json().contains("\"kind\":\"color\",\"alpha\":1,\"color\":[0,0,1,1]"));
    // None (here: no valid color) is transparent.
    let l = run(&[op(Op::FillGradient), 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 2.0, 0.0, 0.0, 1.0, 0.0, op(Op::FillRect), 0.0, 0.0, 1.0, 1.0], &["bogus"], 1.0);
    assert!(l.to_json().contains("\"kind\":\"color\",\"alpha\":1,\"color\":[0,0,0,0]"));
    // Unsorted stops sort; offsets clamp (a NaN one to 0).
    let l = run(&[op(Op::FillGradient), 1.0, 5.0, 5.0, 5.0, 5.0, 0.0, 10.0, 2.0, 1.0, 0.0, 0.0, 1.0, op(Op::FillRect), 0.0, 0.0, 1.0, 1.0], &["#000", "#fff"], 1.0);
    let json = l.to_json();
    assert!(json.contains("\"kind\":\"radial\""));
    assert!(json.contains("\"stops\":[{\"offset\":0,\"color\":[1,1,1,1]},{\"offset\":1,\"color\":[0,0,0,1]}]"));
    let l = run(&[op(Op::FillGradient), 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 3.0, 7.0, 0.0, f32::NAN, 1.0, -3.0, 0.0, op(Op::FillRect), 0.0, 0.0, 1.0, 1.0], &["#000", "#fff"], 1.0);
    let stops = &commands(&l)[0]["paint"]["stops"];
    let offsets: Vec<f64> = stops.as_array().unwrap().iter().map(|s| s["offset"].as_f64().unwrap()).collect();
    assert_eq!(offsets, [0.0, 0.0, 1.0]);
}

// ---- hostile streams ----

#[test]
fn hostile_streams_never_panic() {
    let nan = f32::NAN;
    let inf = f32::INFINITY;
    let bad: &[&[f32]] = &[
        &[op(Op::FillRect), 1.0, 2.0],
        &[op(Op::LineDash), 1e9],
        &[op(Op::LineDash), -5.0],
        &[op(Op::LineDash), nan, 1.0],
        &[op(Op::LineDash), inf, 1.0],
        &[op(Op::LineDash), 1.0, nan, op(Op::StrokeRect), 0.0, 0.0, 1.0, 1.0],
        &[op(Op::FillGradient), 0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 1e9],
        &[op(Op::FillGradient), 0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 4e9, 0.0],
        &[op(Op::FillGradient), 0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, -1.0, 0.0, 0.0],
        &[op(Op::FillGradient), 0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, nan, 0.0, 0.0],
        &[op(Op::FillGradient), 9.0, nan, nan, nan, nan, nan, nan, 1.0, nan, nan, op(Op::FillRect), 0.0, 0.0, 1.0, 1.0],
        &[op(Op::FillGradient), 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 2.0, 0.0, 0.0, 1.0, 0.0, op(Op::FillRect), 0.0, 0.0, 1.0, 1.0],
        &[999.0, 1.0, 2.0, 3.0],
        &[-1.0, 1.0],
        &[0.5, 1.5, 42.9],
        &[op(Op::FillStyle), 1e9, op(Op::FillRect), 0.0, 0.0, 1.0, 1.0],
        &[op(Op::FillStyle), -1.0, op(Op::FillText), 7.0, 0.0, 0.0, 0.0],
        &[op(Op::FillText), nan, 0.0, 0.0, 0.0, op(Op::StrokeText), -1.0, 0.0, 0.0, 0.0, op(Op::StrokeText), 1e30, 0.0, 0.0, 0.0],
        &[op(Op::Font), nan, op(Op::Font), 1e9, op(Op::FillText), 0.0, nan, inf, nan],
        &[nan, nan, nan],
        &[op(Op::Scale), inf, inf, op(Op::FillRect), 0.0, 0.0, 1.0, 1.0],
        &[op(Op::Scale), nan, 1.0, op(Op::Rect), 0.0, 0.0, 1.0, 1.0, op(Op::Fill), 0.0, op(Op::Clip), 0.0],
        &[op(Op::Rotate), inf, op(Op::Arc), 0.0, 0.0, 1.0, 0.0, inf, 0.0, op(Op::Stroke)],
        &[op(Op::Arc), nan, nan, nan, nan, nan, nan, op(Op::Ellipse), 0.0, 0.0, inf, inf, nan, -inf, inf, 1.0, op(Op::Stroke)],
        &[op(Op::Arc), 0.0, 0.0, 1e30, -1e30, 1e30, 1.0, op(Op::ArcTo), nan, 0.0, 1.0, 1.0, 1.0, op(Op::Stroke)],
        &[op(Op::MoveTo), 0.0, 0.0, op(Op::ArcTo), 1.0, 0.0, 1.0, 1.0, inf, op(Op::RoundRect), 0.0, 0.0, -1.0, nan, inf, op(Op::Fill), 7.0],
        &[op(Op::DrawImage), 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        &[op(Op::DrawImage), nan, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 1.0, 1.0, op(Op::DrawImage), 1e30, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 1.0, 1.0],
        &[op(Op::Fill), nan, op(Op::Clip), -1.0, op(Op::TextAlign), nan, op(Op::LineJoin), inf],
    ];
    for (k, cmd) in bad.iter().enumerate() {
        let l = run(cmd, &["#fff"], 1.0);
        // The list stays readable and balanced.
        serde_json::from_str::<Value>(&l.to_json()).unwrap_or_else(|e| panic!("case {k}: {e}"));
        assert_eq!(count(&l, Draw::Save), count(&l, Draw::Restore), "case {k}");
    }
}

#[test]
fn a_stream_ends_at_an_unknown_or_truncated_op() {
    let l = run(&[op(Op::FillRect), 0.0, 0.0, 1.0, 1.0, 999.0, op(Op::FillRect), 0.0, 0.0, 1.0, 1.0], &[], 1.0);
    assert_eq!(count(&l, Draw::FillPath), 1);
    let mut l = DrawList::new();
    assert_eq!(interpret(&[op(Op::Save), op(Op::FillRect), 0.0, 0.0, 1.0], &[] as &[&str], [0, 0], 1.0, &mut l), 1);
    assert_eq!(count(&l, Draw::Restore), 1);
    // A repeat count past the end is a truncated op, not a read past it.
    assert_eq!(interpret(&[op(Op::Save), op(Op::LineDash), 3.0, 1.0, 2.0], &[] as &[&str], [0, 0], 1.0, &mut l), 1);
}

/// A small deterministic generator: no dependency, the same words on every run.
struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u32 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (self.0 >> 33) as u32
    }

    /// Mostly op ids and small numbers, sometimes anything.
    fn word(&mut self) -> f32 {
        match self.next() % 8 {
            0..=3 => (self.next() % 48) as f32,
            4 => (self.next() % 2000) as f32 / 10.0 - 100.0,
            5 => [f32::NAN, f32::INFINITY, -f32::INFINITY, -0.0, 1e30, -1e30, 4e9, f32::MAX][self.next() as usize % 8],
            6 => -((self.next() % 10) as f32),
            _ => f32::from_bits(self.next()),
        }
    }
}

#[test]
fn random_streams_never_panic() {
    let mut rng = Lcg(0x5eed);
    let refs = ["#f00", "bold 12px x", "", "text", "rgba(0,0,0,.5)", "bogus"];
    let mut l = DrawList::new();
    for i in 0..3000 {
        let n = (rng.next() % 96) as usize;
        let mut words: Vec<f32> = Vec::with_capacity(n);
        while words.len() < n {
            // Every other stream is made of real ops with random operands, to get past the first op.
            if i % 2 == 0 {
                words.push(rng.word());
                continue;
            }
            let id = rng.next() % 44;
            words.push(id as f32);
            let (fixed, group) = Op::from_word(id as f32).map_or((0, 0), Op::layout);
            for k in 0..fixed {
                let small = group > 0 && k + 1 == fixed && rng.next() % 4 != 3;
                words.push(if small { (rng.next() % 4) as f32 } else { rng.word() });
            }
        }
        let ops = interpret(&words, &refs, [0, 0], 1.0, &mut l);
        assert!(ops <= words.len());
        let json = l.to_json();
        serde_json::from_str::<Value>(&json).unwrap_or_else(|e| panic!("{e}\n{words:?}\n{json}"));
        assert_eq!(count(&l, Draw::Save), count(&l, Draw::Restore));
        // The random words as a list: the dump reads them without panicking.
        let strings = l.strings().to_vec();
        let _ = json::dump(&words, &strings);
    }
}

// ---- the JSON of a list ----

#[test]
fn json_round_trip_of_written_commands() {
    let mut l = DrawList::new();
    let red = Color { r: 1.0, g: 0.0, b: 0.0, a: 1.0 };
    let blue = Color { r: 0.0, g: 0.0, b: 1.0, a: 0.5 };
    let paint = Paint::radial(1.0, 2.0, 0.5, 3.0, 4.0, 10.0, vec![Stop { offset: 0.0, color: red }, Stop { offset: 1.0, color: blue }]);
    let stroke = Stroke { width: 3.0, dash: [4.0, 2.0].into(), cap: anycanvas::spec::LineCap::Round, ..Stroke::default() };
    let font = Font { family: "Inter".into(), size: 24.0, weight: 700, italic: true };
    let run = TextRun { text: "héllo \"q\"\n", x: 5.0, y: 6.0, max_width: 0.0, font: &font, align: TextAlign::Center, baseline: TextBaseline::Middle, letter_spacing: 1.5 };
    l.stroke_text(&run, &stroke, &paint, 1.0);
    l.draw_image(7, [0.0, 0.0, 10.0, 10.0], [1.0, 1.0, 20.0, 20.0], 0.75);
    l.clear_rect([0.0, 0.0, 1.0, 1.0]);
    let expected = concat!(
        "[\n",
        r#"{"cmd":"strokeText","text":"héllo \"q\"\n","x":5,"y":6,"maxWidth":0,"font":{"family":"Inter","size":24,"weight":700,"italic":true},"align":"center","baseline":"middle","letterSpacing":1.5,"#,
        r#""stroke":{"width":3,"join":"miter","cap":"round","miterLimit":10,"dashOffset":0,"dash":[4,2]},"#,
        r#""paint":{"kind":"radial","alpha":1,"matrix":[10,0,0,10,3,4],"fx":-0.2,"fy":-0.2,"r0":0.05,"spread":"pad","stops":[{"offset":0,"color":[1,0,0,1]},{"offset":1,"color":[0,0,1,0.5]}]}},"#,
        "\n",
        r#"{"cmd":"drawImage","surface":7,"src":[0,0,10,10],"dst":[1,1,20,20],"alpha":0.75},"#,
        "\n",
        r#"{"cmd":"clearRect","rect":[0,0,1,1]}"#,
        "\n]\n",
    );
    assert_eq!(l.to_json(), expected);
    let strings: Vec<&CStr> = l.strings().iter().map(CString::as_c_str).collect();
    assert_eq!(strings, [c"héllo \"q\"\n", c"Inter"]);
    // A caller's own words and strings give the same text.
    let words: Vec<f32> = l.words().to_vec();
    assert_eq!(json::dump(&words, &strings), expected);
    assert_eq!(DrawList::new().to_json(), "[\n]\n");
}

#[test]
fn json_numbers() {
    let words = [Draw::SetTransform as u8 as f32, 6.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -0.0, 0.1, 1e-7];
    assert_eq!(json::dump::<&CStr>(&words, &[]), "[\n{\"cmd\":\"setTransform\",\"matrix\":[null,1e38,-1e38,0,0.1,0.0000001]}\n]\n");
}

#[test]
fn json_of_malformed_lists() {
    let fill = Draw::FillPath as u8 as f32;
    let no: &[&CStr] = &[];
    // An unknown command is skipped by its length.
    assert_eq!(json::dump(&[99.0, 1.0, 5.0, Draw::Save as u8 as f32, 0.0], no), "[\n{\"cmd\":\"?\",\"unknown\":true},\n{\"cmd\":\"save\"}\n]\n");
    // A length past the end, or no length, ends the list.
    assert_eq!(json::dump(&[Draw::Save as u8 as f32, 0.0, 2.0, 5.0, 1.0], no), "[\n{\"cmd\":\"save\"}\n]\n");
    assert_eq!(json::dump(&[Draw::Save as u8 as f32, f32::NAN], no), "[\n]\n");
    // A bad path verb ends its path.
    let json = json::dump(&[fill, 9.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 1.0, 9.0], no);
    assert!(json.contains("\"path\":[[\"?\"]]"), "{json}");
    // A short payload is written as far as it goes, then the dump ends.
    let json = json::dump(&[fill, 3.0, 0.0, 0.0, 1.0, Draw::Save as u8 as f32, 0.0], no);
    assert!(json.starts_with("[\n{\"cmd\":\"fillPath\",\"rule\":\"nonzero\",\"paint\":{\"kind\":\"color\",\"alpha\":1,\"color\":[0,0,0,0]}"), "{json}");
    assert!(!json.contains("save"));
    // A string index out of the table is "".
    let text = [Draw::FillText as u8 as f32, 3.0, 5.0, 1.0, 2.0];
    assert!(json::dump(&text, no).contains("\"text\":\"\",\"x\":1,\"y\":2"));
    // Every prefix of a real list reads without panicking.
    let l = run(&[op(Op::FillGradient), 1.0, 0.0, 0.0, 1.0, 1.0, 0.0, 5.0, 2.0, 0.0, 0.0, 1.0, 1.0, op(Op::LineDash), 1.0, 2.0, op(Op::FillText), 2.0, 0.0, 0.0, 0.0, op(Op::StrokeText), 2.0, 0.0, 0.0, 0.0, op(Op::Arc), 0.0, 0.0, 5.0, 0.0, 3.0, 0.0, op(Op::Stroke)], &["#000", "#fff", "t"], 1.0);
    for n in 0..=l.words().len() {
        serde_json::from_str::<Value>(&json::dump(&l.words()[..n], l.strings())).unwrap();
    }
}

/// A canvas of 392.727 × 181.818 units at 2 px per unit has a surface of 785 × 364 px: redrawing its
/// own snapshot over the whole of it is a copy, px for px, at its size in units and at its size in px
/// alike. Resampled, a drawing app's picture gets softer with every stroke it commits.
#[test]
fn a_canvas_redraws_its_own_snapshot_px_for_px() {
    let blit = |w: f32, h: f32| {
        let cmd = [op(Op::DrawImage), 7.0, 0.0, 0.0, 785.0, 364.0, 0.0, 0.0, w, h];
        let mut l = DrawList::new();
        interpret(&cmd, &[] as &[&str], [785, 364], 2.0, &mut l);
        let cmds = commands(&l);
        assert_eq!(cmds.len(), 1, "device px, so no transform");
        assert_eq!(cmds[0]["src"], serde_json::json!([0, 0, 785, 364]));
        cmds[0]["dst"].clone()
    };
    assert_eq!(blit(1080.0 / 2.75, 500.0 / 2.75), serde_json::json!([0, 0, 785, 364]));
    assert_eq!(blit(785.0 / 2.0, 364.0 / 2.0), serde_json::json!([0, 0, 785, 364]));
    assert_eq!(blit(393.0, 182.0), serde_json::json!([0, 0, 786, 364]), "a px larger is a real scale");
}

#[test]
fn an_upright_image_is_in_device_px_and_a_turned_one_in_its_own_space() {
    let image = [op(Op::DrawImage), 7.0, 0.0, 0.0, 10.0, 10.0, 1.0, 2.0, 5.2, 5.0];
    // Scaled: not a copy, so not moved to whole px. The fill after it gets its transform back.
    let cmd = [&[op(Op::Translate), 0.1, 0.0][..], &image, &[op(Op::ClearRect), 0.0, 0.0, 1.0, 1.0]].concat();
    let cmds = commands(&run(&cmd, &[], 2.0));
    let names: Vec<&str> = cmds.iter().map(|c| c["cmd"].as_str().unwrap()).collect();
    assert_eq!(names, ["drawImage", "setTransform", "clearRect"]);
    let dst: Vec<f64> = cmds[0]["dst"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
    assert!(dst.iter().zip([2.2, 4.0, 10.4, 10.0]).all(|(a, b)| near(*a, b, 1e-4)), "{dst:?}");
    for turn in [&[op(Op::Rotate), 0.5][..], &[op(Op::Scale), -1.0, 1.0]] {
        let cmds = commands(&run(&[turn, &image].concat(), &[], 2.0));
        assert_eq!(cmds[0]["cmd"], "setTransform");
        assert_eq!(cmds[1]["dst"][0], 1);
    }
}
