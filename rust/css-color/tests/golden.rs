//! The color golden, tests/golden/colors: corpus.json (the syntax cases, by group) and every name, lower
//! and UPPER case → expected.json, one line per input. The TS twin (tests/ts/cssColor.test.ts) must
//! produce the same bytes and the same float32 bits from the same file, and know the same names.
//! ANYCANVAS_BLESS=1 rewrites it after an intended change: review the diff.

use std::path::Path;

use anycanvas_css_color::{parse, to_byte, to_rgba8, NAMED_COLORS};
use serde::Deserialize;

#[derive(Deserialize)]
struct Golden {
    names: Vec<String>,
    cases: Vec<serde_json::Value>,
}

fn read(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/golden/colors").join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display())).replace("\r\n", "\n")
}

fn golden() -> Golden {
    serde_json::from_str(&read("expected.json")).expect("expected.json")
}

/// The text of expected.json as this crate makes it.
fn rendered() -> String {
    let corpus: serde_json::Map<String, serde_json::Value> = serde_json::from_str(&read("corpus.json")).expect("corpus.json");
    let names: Vec<&str> = NAMED_COLORS.iter().map(|(n, _)| *n).chain(["transparent", "clear"]).collect();
    let syntax = corpus.values().flat_map(|g| g.as_array().expect("a group")).map(|v| v.as_str().expect("a string").to_owned());
    let lines: Vec<String> = syntax
        .chain(names.iter().flat_map(|n| [n.to_string(), n.to_uppercase()]))
        .map(|input| {
            let color = parse(&input);
            let hex = color.map_or("null".to_owned(), |c| format!("\"{}\"", hex8(to_rgba8(c))));
            let rgba = color.map_or("null".to_owned(), |c| {
                // `+ 0.0` folds -0.
                let [r, g, b, a] = [c.r, c.g, c.b, c.a].map(|v| v + 0.0);
                format!("[{r},{g},{b},{a}]")
            });
            format!("{{\"in\":{},\"rgba8\":{hex},\"rgba\":{rgba}}}", serde_json::to_string(&input).unwrap())
        })
        .collect();
    format!("{{\"names\":{},\n\"cases\":[\n{}\n]}}\n", serde_json::to_string(&names).unwrap(), lines.join(",\n"))
}

#[test]
fn the_golden_is_what_the_crate_makes() {
    let text = rendered();
    if std::env::var_os("ANYCANVAS_BLESS").is_some() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/golden/colors/expected.json");
        return std::fs::write(path, text).expect("expected.json");
    }
    let expected = read("expected.json");
    let differs = text.lines().zip(expected.lines()).find(|(a, b)| a != b);
    assert!(text == expected, "{differs:?}");
}

fn hex8(v: u32) -> String {
    format!("#{v:08x}")
}

#[test]
fn the_golden_covers_the_corpus_and_every_name_in_both_cases() {
    let g = golden();
    assert!(g.cases.len() > g.names.len() * 2);
}

#[test]
fn the_same_name_table() {
    let g = golden();
    // The golden lists the keywords with the names.
    let mut ours: Vec<&str> = NAMED_COLORS.iter().map(|(n, _)| *n).chain(["transparent", "clear"]).collect();
    let mut theirs: Vec<&str> = g.names.iter().map(String::as_str).collect();
    ours.sort_unstable();
    theirs.sort_unstable();
    assert_eq!(ours, theirs);
    // The table is binary-searched: it must be sorted.
    assert!(NAMED_COLORS.windows(2).all(|w| w[0].0 < w[1].0), "NAMED_COLORS is not sorted");
    for (name, rgb) in NAMED_COLORS {
        assert_eq!(parse(name).map(to_rgba8), Some((rgb << 8) | 0xff), "{name}");
    }
}

#[test]
fn a_string_stops_at_an_embedded_nul_like_the_c_string() {
    assert_eq!(parse("red\0junk"), parse("red"));
    assert_eq!(parse("\0red"), None);
}

#[test]
fn bytes_float32_clamp_round_half_up() {
    assert_eq!(to_byte(0.5), 128);
    assert_eq!(to_byte(0.8), 204);
    assert_eq!(to_byte(0.3), 77);
    assert_eq!(to_byte(f32::NAN), 0);
    assert_eq!(to_byte(-1.0), 0);
    assert_eq!(to_byte(2.0), 255);
    for k in 0..=255u32 {
        assert_eq!(to_byte(k as f32 / 255.0), k);
    }
}
