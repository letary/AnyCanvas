//! What the SVG front end promises: how a document is read where parsers commonly go wrong, and that
//! no document is dangerous. The geometry itself is in the goldens (tests/golden.rs).

use anycanvas::{Color, DrawList, Svg, looks_like_svg};
use serde_json::Value;

/// The commands of a document at its natural size.
fn draw(markup: &str) -> Vec<Value> {
    let svg = Svg::parse(markup.as_bytes()).unwrap_or_else(|| panic!("does not parse: {markup}"));
    let mut list = DrawList::new();
    svg.draw(&mut list, 0.0, 0.0, None);
    commands(&list)
}

fn commands(list: &DrawList) -> Vec<Value> {
    serde_json::from_str(&list.to_json()).expect("the dump is JSON")
}

/// The commands of a 100 × 100 document with this content.
fn body(content: &str) -> Vec<Value> {
    draw(&format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100">{content}</svg>"#))
}

fn numbers(v: &Value) -> Vec<f64> {
    v.as_array().unwrap().iter().map(|n| n.as_f64().unwrap()).collect()
}

#[track_caller]
fn near(v: &Value, expected: &[f64]) {
    let got = numbers(v);
    assert!(got.len() == expected.len() && got.iter().zip(expected).all(|(a, b)| (a - b).abs() < 1e-3), "{got:?} is not {expected:?}");
}

#[track_caller]
fn color(content: &str, expected: [f64; 4]) {
    near(&body(content)[0]["paint"]["color"], &expected);
}

/// The path of the only command, as the dump writes it.
fn path(d: &str) -> String {
    let c = body(&format!(r#"<path d="{d}"/>"#));
    c.first().map_or(String::new(), |c| c["path"].to_string())
}

const RED: [f64; 4] = [1.0, 0.0, 0.0, 1.0];
const BLUE: [f64; 4] = [0.0, 0.0, 1.0, 1.0];

#[test]
fn the_cascade_is_the_attribute_then_the_class_then_the_style() {
    let rect = r#"width="9" height="9""#;
    color(&format!(r#"<rect style="fill:red" fill="blue" {rect}/>"#), RED);
    color(&format!(r#"<style>.a{{fill:red}}</style><rect class="a" fill="blue" {rect}/>"#), RED);
    color(&format!(r#"<style>.a{{fill:blue}}</style><rect style="fill:red" class="a" {rect}/>"#), RED);
    // Of two rules the later one, whatever the order in `class`; a rule holds for what is before it.
    color(&format!(r#"<rect class="b a" {rect}/><style>.a{{fill:blue}} .b{{fill:red}}</style>"#), RED);
    color(&format!(r#"<style><![CDATA[ /* .a{{}} */ @media x {{ .a{{fill:blue}} }} .b, .a {{ fill : red !important }} ]]></style><rect class="a" {rect}/>"#), RED);
    color(&format!(r#"<style type="x">.a{{fill:blue}}</style><style type="text/CSS">.b{{fill:red}}</style><rect class="a b" {rect}/>"#), RED);
    // An invalid value is no declaration.
    color(&format!(r#"<g fill="red"><rect fill="nonsense" {rect}/></g>"#), RED);
    color(&format!(r#"<g color="red" fill="currentColor"><rect {rect}/></g>"#), RED);
}

#[test]
fn opacity_multiplies_down_the_tree_and_display_none_removes_it() {
    let c = body(r#"<g opacity="0.5"><rect opacity="50%" fill-opacity="0.5" width="9" height="9"/></g>"#);
    assert_eq!(c[0]["paint"]["alpha"], 0.25);
    near(&c[0]["paint"]["color"], &[0.0, 0.0, 0.0, 0.5]);
    assert!(body(r#"<g display="none"><rect display="inline" width="9" height="9"/></g>"#).is_empty());
    assert_eq!(body(r#"<g visibility="hidden"><rect width="9" height="9"/><rect visibility="visible" width="9" height="9"/></g>"#).len(), 1);
}

#[test]
fn what_is_only_referred_to_is_not_drawn() {
    for name in ["defs", "clipPath", "mask", "symbol", "pattern", "marker"] {
        let c = body(&format!(r#"<{name}><g><rect width="9" height="9"/></g><text>x</text></{name}><circle r="5"/>"#));
        assert_eq!(c.len(), 1, "{name}");
    }
}

#[test]
fn path_data_is_read_as_written() {
    assert_eq!(path("M1 2L3 4"), r#"[["M",1,2],["L",3,4]]"#);
    assert_eq!(path("m1-2.5.5 1e1"), r#"[["M",1,-2.5],["L",1.5,7.5]]"#, "numbers with no separators; a moveto's pairs are linetos");
    assert_eq!(path("M1 1h2v2zl5 0"), r#"[["M",1,1],["L",3,1],["L",3,3],["Z"],["M",1,1],["L",6,1]]"#, "after a close, from the start");
    assert_eq!(path("M0 0Q5 5 10 0T20 0"), r#"[["M",0,0],["Q",5,5,10,0],["Q",15,-5,20,0]]"#);
    assert_eq!(path("M0 0C0 5 5 5 5 0S10-5 10 0"), r#"[["M",0,0],["C",0,5,5,5,5,0],["C",5,-5,10,-5,10,0]]"#);
    assert_eq!(path("M0 0Q5 5 10 0S15 5 20 0"), r#"[["M",0,0],["Q",5,5,10,0],["C",10,0,15,5,20,0]]"#, "S reflects a cubic's control only");
    assert_eq!(path("M9 9M1 1L2 2M5 5"), r#"[["M",1,1],["L",2,2]]"#, "a subpath with no segment is nothing");
    assert_eq!(path("M1 1L4 4Z"), r#"[["M",1,1],["L",4,4],["Z"]]"#, "a last coordinate of 4 is no CLOSE");
    // Up to the error.
    assert_eq!(path("M1 1L2 2L3"), r#"[["M",1,1],["L",2,2]]"#);
    assert_eq!(path("M1 1L2 2X3 3L4 4"), r#"[["M",1,1],["L",2,2]]"#);
    assert_eq!(path("L2 2"), "");
}

#[test]
fn an_arc_ends_where_it_was_told_and_takes_flags_without_separators() {
    let c = body(r#"<path d="M10 20a10 10 0 1120 0"/>"#);
    let p = c[0]["path"].as_array().unwrap();
    near(&Value::from(p.last().unwrap().as_array().unwrap()[5..].to_vec()), &[30.0, 20.0]);
    // Half a circle over the top: the sweep flag is 1.
    let top = p.iter().skip(1).flat_map(|s| s.as_array().unwrap()[1..].chunks(2).map(|c| c[1].as_f64().unwrap()).collect::<Vec<_>>()).fold(99.0, f64::min);
    assert!((top - 10.0).abs() < 1e-3, "{top}");
    // A quarter is one cubic.
    assert_eq!(path("M10 0A10 10 0 0 1 0 10").matches('C').count(), 1);
    assert_eq!(path("M1 1A0 5 0 0 1 9 9"), r#"[["M",1,1],["L",9,9]]"#, "no radius: a line");
}

#[test]
fn a_transform_list_is_whole_or_nothing() {
    let start = |t: &str| body(&format!(r#"<path transform="{t}" d="M1 2L9 9"/>"#))[0]["path"][0].to_string();
    assert_eq!(start("translate(10)scale(2 , 3),translate(1-1)"), r#"["M",14,3]"#);
    assert_eq!(start("rotate(90 1 1)"), r#"["M",0,1]"#);
    assert_eq!(start("translate(10px, 5px)"), r#"["M",11,7]"#, "as CSS writes it");
    for bad in ["translate(0,7282, 0,9693)", "translate(5) scale()", "translate(5) spin(3)", "translate(5", "matrix(1 0 0 1 5)", "none", ""] {
        assert_eq!(start(bad), r#"["M",1,2]"#, "{bad}");
    }
}

#[test]
fn the_viewport_keeps_the_aspect_and_one_side_gives_the_other() {
    let size = |attrs: &str| Svg::parse(format!(r#"<svg {attrs}><svg width="7" height="7"/><rect x="1" width="2" height="3"/></svg>"#).as_bytes()).map(|s| s.size());
    assert_eq!(size(r#"viewBox="0 0 20 10""#), Some((20.0, 10.0)));
    assert_eq!(size(r#"viewBox="0 0 20 10" width="40""#), Some((40.0, 20.0)));
    assert_eq!(size(r#"viewBox="0 0 20 10" width="100%" height="5""#), Some((10.0, 5.0)));
    assert_eq!(size(r#"width="1in" height="3pc""#), Some((96.0, 48.0)));
    assert_eq!(size(""), Some((2.0, 3.0)), "what is drawn says it");
    assert!(Svg::parse(b"<svg></svg>").is_none());

    let x = |align: &str| {
        let c = draw(&format!(r#"<svg width="30" height="10" viewBox="0 0 10 10" {align}><rect width="10" height="10"/></svg>"#));
        (c[0]["path"][0][1].as_f64().unwrap(), c[0]["path"][1][1].as_f64().unwrap())
    };
    assert_eq!(x(""), (10.0, 20.0));
    assert_eq!(x(r#"preserveAspectRatio="xMinYMid""#), (0.0, 10.0));
    assert_eq!(x(r#"preserveAspectRatio="xMaxYMid meet""#), (20.0, 30.0));
    assert_eq!(x(r#"preserveAspectRatio="none""#), (0.0, 30.0));
    assert_eq!(x(r#"preserveAspectRatio="xMidYMid slice""#), (0.0, 30.0));
}

#[test]
fn draw_fits_the_document_and_tints_it() {
    let svg = Svg::parse(br#"<svg width="10" height="20"><rect opacity="0.5" fill="red" fill-opacity="0.5" width="10" height="20"/></svg>"#).unwrap();
    let mut list = DrawList::new();
    svg.draw(&mut list, 40.0, 40.0, Some(Color { r: 0.0, g: 0.0, b: 1.0, a: 1.0 }));
    let c = commands(&list);
    near(&c[0]["matrix"], &[2.0, 0.0, 0.0, 2.0, 10.0, 0.0]);
    near(&c[1]["paint"]["color"], &BLUE);
    assert_eq!(c[1]["paint"]["alpha"], 0.5);
}

#[test]
fn a_gradient_lies_on_the_bounds_or_in_the_user_space() {
    let stops = r#"<stop stop-color="red"/><stop offset="1" stop-color="blue"/>"#;
    let paint = |gradient: &str, shape: &str| body(&format!("{shape}{gradient}"))[0]["paint"].clone();
    let rect = r#"<rect x="10" y="10" width="40" height="20" fill="url(#g)"/>"#;
    let p = paint(&format!(r#"<linearGradient id="g">{stops}</linearGradient>"#), rect);
    near(&p["matrix"], &[40.0, 0.0, 0.0, 40.0, 10.0, 10.0]);
    // Corner to corner of a box that is no square: the lines of equal color run along the other
    // diagonal, so the axis is the perpendicular to it.
    let p = paint(&format!(r#"<linearGradient id="g" x2="1" y2="1">{stops}</linearGradient>"#), rect);
    let m = numbers(&p["matrix"]);
    assert!((m[0] * 40.0 - m[1] * 20.0).abs() < 1e-2, "{m:?} is across the other diagonal");
    // A radial one is an ellipse there.
    let p = paint(&format!(r#"<radialGradient id="g">{stops}</radialGradient>"#), rect);
    near(&p["matrix"], &[20.0, 0.0, 0.0, 10.0, 30.0, 20.0]);
    let p = paint(&format!(r#"<linearGradient id="g" gradientUnits="userSpaceOnUse" x1="10%" x2="20">{stops}</linearGradient>"#), rect);
    near(&p["matrix"], &[10.0, 0.0, 0.0, 10.0, 10.0, 0.0]);
}

#[test]
fn a_transparent_stop_keeps_its_color() {
    let c = body(r##"<linearGradient id="g"><stop stop-color="#fff"/><stop offset="1" stop-color="red" stop-opacity="0"/></linearGradient><circle r="5" fill="url(#g)"/>"##);
    near(&c[0]["paint"]["stops"][1]["color"], &[1.0, 0.0, 0.0, 0.0]);
}

#[test]
fn a_gradient_takes_what_it_lacks_from_the_one_it_refers_to() {
    let c = body(
        r##"<defs><linearGradient id="b" href="#a" x2="50"/>
        <linearGradient id="a" gradientUnits="userSpaceOnUse" x1="10" x2="99" spreadMethod="repeat"><stop offset="0.6"/><stop offset="0.2" stop-color="red"/></linearGradient>
        <linearGradient id="loop" xlink:href="#loop"/></defs>
        <rect width="9" height="9" fill="url(#b)"/><rect width="9" height="9" fill="url(#loop)"/>
        <rect width="9" height="9" fill="url('#none') red"/><rect width="9" height="9" fill="url(#none)"/>"##,
    );
    assert_eq!(c.len(), 2, "a gradient with no stops and one that is not there paint nothing");
    near(&c[0]["paint"]["matrix"], &[40.0, 0.0, 0.0, 40.0, 10.0, 0.0]);
    assert_eq!(c[0]["paint"]["spread"], "repeat");
    near(&Value::from(vec![c[0]["paint"]["stops"][1]["offset"].clone()]), &[0.6]);
    near(&c[1]["paint"]["color"], &RED);
}

#[test]
fn a_stroke_scales_with_the_shape_and_an_uneven_scale_deforms_it() {
    let c = body(r#"<path transform="scale(2)" d="M0 0h5" fill="none" stroke="red" stroke-width="3" stroke-dasharray="1 2 3"/>"#);
    assert_eq!(c.len(), 1);
    assert_eq!(c[0]["stroke"]["width"], 6.0);
    near(&c[0]["stroke"]["dash"], &[2.0, 4.0, 6.0, 2.0, 4.0, 6.0]);
    assert_eq!(c[0]["stroke"]["miterLimit"], 4.0);
    let c = body(r#"<path transform="scale(2 1)" d="M0 0h5" stroke="red" stroke-width="3"/><circle r="5"/>"#);
    near(&c[0]["matrix"], &[2.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
    assert_eq!(c[2]["stroke"]["width"], 3.0);
    near(&c[3]["matrix"], &[1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
    // paint-order
    let c = body(r#"<circle r="5" stroke="red" paint-order="stroke"/>"#);
    assert_eq!((&c[0]["cmd"], &c[1]["cmd"]), (&"strokePath".into(), &"fillPath".into()));
}

#[test]
fn text_runs_are_one_per_position() {
    let c = body(
        r#"<g font-size="10" font-family="'A, B', C"><text x="5" y="20" dy="1em"> one
        <tspan font-weight="bold">two</tspan> &amp; &#x41;<title>no</title><tspan x="50" fill="red" text-anchor="end">three</tspan></text></g>"#,
    );
    let texts: Vec<_> = c.iter().filter(|c| c["cmd"] == "fillText").collect();
    assert_eq!(texts.len(), 2);
    let at = |c: &Value| (c["text"].as_str().unwrap().to_owned(), c["x"].as_f64().unwrap(), c["y"].as_f64().unwrap());
    assert_eq!(at(texts[0]), ("one two & A".to_owned(), 5.0, 30.0));
    assert_eq!((&texts[0]["font"]["family"], &texts[0]["font"]["weight"]), (&"A, B".into(), &400.into()));
    assert_eq!(at(texts[1]), ("three".to_owned(), 50.0, 30.0));
    assert_eq!(texts[1]["align"], "end");
}

#[test]
fn markup_is_forgiven() {
    let circle = r#"<circle r="5"/>"#;
    // A `>` and a tag inside a comment, a quoted `>`, a DOCTYPE with a subset, a prefix.
    assert_eq!(body(&format!("<!-- > <rect/> -->{circle}")).len(), 1);
    assert_eq!(body(r#"<circle id="a>b" r="5"/>"#).len(), 1);
    assert_eq!(draw(r#"<?xml version="1.0"?><!DOCTYPE svg [ <!ENTITY a "b"> ]><svg:svg viewBox="0 0 9 9"><svg:circle r="5"/></svg:svg>"#).len(), 1);
    // End tags that are missing, stray or crossed; a document cut in the middle.
    assert_eq!(body(&format!("</g><g fill='red'><a></g>{circle}"))[0]["paint"]["color"][0], 0.0);
    assert_eq!(draw(&format!(r#"<svg viewBox="0 0 9 9">{circle}<circle r="#)).len(), 1);
    assert_eq!(draw(&format!(r#"<svg viewBox="0 0 9 9">{circle}<circle r="5><circle r="5"/>"#)).len(), 2, "an unclosed quote costs its own tag");
    assert!(Svg::parse(b"\xff\xfe<svg").is_none());
    assert!(Svg::parse(b"").is_none());
}

#[test]
fn svg_is_told_from_other_bytes() {
    assert!(looks_like_svg(b"<?xml version='1.0'?>\n<SVG>"));
    assert!(!looks_like_svg(b"\x89PNG"));
    assert!(!looks_like_svg(b"<sv"));
    assert!(!looks_like_svg(&[vec![b' '; 600], b"<svg".to_vec()].concat()));
}

#[test]
fn numbers_out_of_range_reach_no_painter() {
    for c in [
        body(r#"<path d="M1e999 1L1e38 1e38L-1e38 3" transform="scale(1e30)"/>"#),
        body(r#"<circle r="1e38" transform="scale(1e38)"/>"#),
        body(r#"<circle r="5" transform="scale(0)"/>"#),
        body(r#"<circle r="5" transform="matrix(1e30 1e30 1e30 1e30 0 0)"/>"#),
    ] {
        assert!(c.is_empty(), "{c:?}");
    }
}

/// The fill paths of a document's commands, each with the transform and the clips it is under.
fn kinds(c: &[Value]) -> Vec<&str> {
    c.iter().map(|c| c["cmd"].as_str().unwrap()).collect()
}

#[test]
fn a_use_draws_what_it_refers_to_in_its_own_place_and_style() {
    let r = r#"<rect id="r" width="5" height="5"/>"#;
    let start = |c: &Value| (c["path"][0][1].as_f64().unwrap(), c["path"][0][2].as_f64().unwrap());
    // Before its target, with x / y after its transform; the target's parent gives it nothing.
    let c = body(&format!(r##"<use href="#r" x="10" y="20" transform="scale(2)" fill="red"/><g fill="blue" transform="scale(9)">{r}</g>"##));
    assert_eq!((c.len(), start(&c[0])), (2, (20.0, 40.0)));
    near(&c[0]["paint"]["color"], &RED);
    // What the target says itself goes before; xlink too; a group with its content.
    let c = body(r##"<defs><g id="g"><rect fill="blue" width="5" height="5"/><circle r="2"/><title>t</title></g></defs><use xlink:href="#g" fill="red" opacity="0.5"><rect width="9" height="9"/></use>"##);
    assert_eq!(c.len(), 2);
    near(&c[0]["paint"]["color"], &BLUE);
    near(&c[1]["paint"]["color"], &RED);
    assert_eq!(c[1]["paint"]["alpha"], 0.5);
    // Nothing: a use in what is not drawn, of nothing, of another document, hidden.
    let c = body(&format!(r##"<defs>{r}<use href="#r"/></defs><use href="#no"/><use href="a.svg#r"/><use href="#r" display="none"/><use/>"##));
    assert!(c.is_empty());
    // An end tag too many inside the target closes nothing around the <use>.
    let c = body(r##"<defs><g id="g"><circle r="2"/></g></defs><g fill="red"><use href="#g"/><circle r="3"/></g>"##);
    near(&c[1]["paint"]["color"], &RED);
}

#[test]
fn a_symbol_fits_into_the_use() {
    let icon = r#"<symbol id="i" viewBox="0 0 10 10"><rect width="10" height="10"/></symbol>"#;
    let corners = |c: &Value| (numbers(&Value::from(c["path"][0].as_array().unwrap()[1..].to_vec())), numbers(&Value::from(c["path"][2].as_array().unwrap()[1..].to_vec())));
    let c = body(&format!(r##"{icon}<use href="#i" x="20" y="30" width="40" height="20"/>"##));
    assert_eq!(c.len(), 1, "what does not stick out needs no clip");
    assert_eq!(corners(&c[0]), (vec![30.0, 30.0], vec![50.0, 50.0]));
    // With no size, the whole viewport.
    let c = body(&format!(r##"{icon}<use href="#i"/>"##));
    assert_eq!(corners(&c[0]), (vec![0.0, 0.0], vec![100.0, 100.0]));
    assert!(body(&format!(r##"{icon}<use href="#i" width="0"/>"##)).is_empty());
}

#[test]
fn a_nested_svg_has_a_viewport_and_clips_to_it() {
    let nested = |attrs: &str, content: &str| body(&format!(r#"<svg x="10" y="10" width="20" height="20" {attrs}>{content}</svg><circle r="5"/>"#));
    let c = nested(r#"viewBox="0 0 10 10""#, r#"<rect width="50%" height="100%"/>"#);
    assert_eq!(kinds(&c), ["fillPath", "fillPath"]);
    assert_eq!(numbers(&Value::from(c[0]["path"][2].as_array().unwrap()[1..].to_vec())), [20.0, 30.0], "percentages are of its own viewBox");
    let big = r#"<rect width="99" height="9"/>"#;
    let c = nested("", big);
    assert_eq!(kinds(&c), ["save", "clip", "fillPath", "restore", "fillPath"]);
    assert_eq!(c[1]["path"].to_string(), r#"[["M",10,10],["L",30,10],["L",30,30],["L",10,30],["Z"]]"#);
    assert_eq!(kinds(&nested(r#"overflow="visible""#, big)), ["fillPath", "fillPath"]);
    assert_eq!(kinds(&nested(r#"style="overflow:visible""#, big)), ["fillPath", "fillPath"]);
    // A text may reach anywhere; a clip with nothing in it is none.
    assert_eq!(kinds(&nested("", "<text>a</text>"))[..2], ["save", "clip"]);
    assert_eq!(kinds(&nested("", "")), ["fillPath"]);
    // The inner one sticks out of both.
    let c = nested("", &format!(r#"<svg width="15" height="15">{big}</svg>"#));
    assert_eq!(kinds(&c), ["save", "clip", "save", "clip", "fillPath", "restore", "restore", "fillPath"]);
    // The transform after a clip is the one before it.
    let svg = Svg::parse(format!(r#"<svg viewBox="0 0 9 9"><svg width="5" height="5">{big}</svg><path transform="skewX(9)" stroke="red" d="M0 0h1"/></svg>"#).as_bytes()).unwrap();
    let mut list = DrawList::new();
    svg.draw(&mut list, 18.0, 18.0, None);
    assert_eq!(kinds(&commands(&list)), ["save", "setTransform", "clip", "fillPath", "restore", "setTransform", "fillPath", "strokePath"]);
}

#[test]
fn a_use_never_runs_away() {
    // Of itself, of what it is in, around a loop.
    for s in [
        r##"<use id="a" href="#a"/>"##,
        r##"<g id="a"><circle r="1"/><use href="#a"/></g>"##,
        r##"<g id="a"><use href="#b"/></g><g id="b"><use href="#a"/><circle r="1"/></g>"##,
        r##"<svg id="s" width="5" height="5"><use href="#s"/></svg>"##,
    ] {
        assert!(body(s).len() < 10, "{s}");
    }
    let start = std::time::Instant::now();
    // Ten times ten times … a billion shapes; a long chain of one in another; many of a large one.
    let levels: String = (1..10).map(|i| format!(r##"<g id="l{i}">{}</g>"##, format!(r##"<use href="#l{}"/>"##, i - 1).repeat(10))).collect();
    body(&format!(r#"<defs><g id="l0"><circle r="1"/></g>{levels}</defs>{}"#, r##"<use href="#l9"/>"##));
    let chain: String = (1..30_000).map(|i| format!(r##"<g id="c{i}"><use href="#c{}"/></g>"##, i + 1)).collect();
    body(&format!("{chain}{}", "<g>".repeat(30_000) + &r##"<use href="#c1"/>"##.repeat(30_000)));
    body(&format!(r##"<path id="p" d="M0 0{}"/>{}"##, "h1".repeat(50_000), r##"<use href="#p"/>"##.repeat(5_000)));
    assert!(start.elapsed().as_secs() < 20, "{:?}", start.elapsed());
}

/// Cost stays in proportion to the document: none of these may take long, whatever the pile.
#[test]
fn a_pile_of_anything_is_linear() {
    let n = 60_000;
    let start = std::time::Instant::now();
    for s in [
        "<g>".repeat(n),
        format!("{}{}", "<g>".repeat(n), "</a>".repeat(n)),
        "<a b='".repeat(n),
        "<text>".repeat(n),
        format!("<svg viewBox='0 0 9 9'><text>{}", "<tspan x='1'>a".repeat(n)),
        format!("<path d='M{}'/>", "1 1z".repeat(n)),
        format!("<style>{}</style><g class='a'/>", ".a{fill:red}".repeat(n)),
        "&#".repeat(n),
        "<!".repeat(n),
        "<linearGradient id='a' href='#a'>".repeat(n),
    ] {
        Svg::parse(format!("<svg viewBox='0 0 9 9'>{s}").as_bytes());
    }
    assert!(start.elapsed().as_secs() < 20, "{:?}", start.elapsed());
}
