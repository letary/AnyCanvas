//! The golden draw lists: every tests/golden/streams/*.json (an opcode stream) and
//! tests/golden/svg/*.svg becomes a draw list whose JSON and binary must equal
//! tests/golden/expected/<name>.json / .bin byte for byte. The .bin is what the TS and Swift tests
//! decode. `ANYCANVAS_BLESS=1 cargo test --test golden` rewrites the expected files: review the diff.
//!
//! An SVG renders at its natural size unless a sidecar <name>.svg.json says
//! `{"fit": [w, h], "tint": "#..."}`.

use std::fs;
use std::path::{Path, PathBuf};

use anycanvas::{DrawList, interpret};
use serde_json::Value;

fn golden_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/golden")
}

/// The files of `dir` with extension `ext`, sorted.
fn files(dir: &Path, ext: &str) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == ext))
        .collect();
    out.sort();
    out
}

fn stem(file: &Path) -> String {
    file.file_stem().unwrap().to_string_lossy().into_owned()
}

/// `{"cmd": [numbers], "refs": [strings], "scale"?: number}`, read as tools/common/stream.h reads
/// it: a non-number word is 0, a non-string ref "".
fn stream(file: &Path) -> DrawList {
    let text = fs::read(file).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
    let v: Value = serde_json::from_slice(&text).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
    let cmd: Vec<f32> = v["cmd"].as_array().expect("cmd").iter().map(|n| n.as_f64().unwrap_or(0.0) as f32).collect();
    let refs: Vec<&str> = v["refs"].as_array().expect("refs").iter().map(|s| s.as_str().unwrap_or("")).collect();
    let scale = v["scale"].as_f64().map_or(1.0, |s| s as f32);
    let mut list = DrawList::new();
    interpret(&cmd, &refs, [0, 0], scale, &mut list);
    list
}

fn svg(file: &Path) -> Option<DrawList> {
    use anycanvas::{Color, Svg};
    let markup = fs::read(file).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
    let (mut w, mut h, mut tint) = (0.0, 0.0, None);
    let sidecar = PathBuf::from(format!("{}.json", file.display()));
    if let Some(v) = fs::read(&sidecar).ok().and_then(|t| serde_json::from_slice::<Value>(&t).ok()) {
        if let Some([fw, fh]) = v["fit"].as_array().map(Vec::as_slice) {
            (w, h) = (fw.as_f64().unwrap_or(0.0) as f32, fh.as_f64().unwrap_or(0.0) as f32);
        }
        tint = v["tint"].as_str().and_then(Color::parse);
    }
    let mut list = DrawList::new();
    // A hostile input: the empty list is the expected outcome.
    if let Some(svg) = Svg::parse(&markup) {
        svg.draw(&mut list, w, h, tint);
    }
    Some(list)
}

/// u32 word count, the words, u32 string count, then per string u32 byte length + bytes (no NUL),
/// all little-endian.
fn binary(list: &DrawList) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend((list.words().len() as u32).to_le_bytes());
    list.words().iter().for_each(|w| out.extend(w.to_le_bytes()));
    out.extend((list.strings().len() as u32).to_le_bytes());
    for s in list.strings() {
        out.extend((s.as_bytes().len() as u32).to_le_bytes());
        out.extend(s.as_bytes());
    }
    out
}

/// The first line where two texts differ.
fn first_diff(expected: &str, actual: &str) -> String {
    let mut e = expected.lines();
    let mut a = actual.lines();
    for n in 1.. {
        match (e.next(), a.next()) {
            (None, None) => return "same lines, other line ends".into(),
            (x, y) if x != y => return format!("line {n}\n    expected: {}\n    actual:   {}", x.unwrap_or("<end>"), y.unwrap_or("<end>")),
            _ => {}
        }
    }
    unreachable!()
}

#[test]
fn golden() {
    let root = golden_dir();
    let bless = std::env::var("ANYCANVAS_BLESS").is_ok_and(|v| v == "1");
    let mut cases = Vec::new();
    for file in files(&root.join("streams"), "json") {
        cases.push((format!("stream-{}", stem(&file)), stream(&file)));
    }
    for file in files(&root.join("svg"), "svg") {
        match svg(&file) {
            Some(list) => cases.push((format!("svg-{}", stem(&file)), list)),
            None => eprintln!("  skipped svg-{} (no SVG module yet)", stem(&file)),
        }
    }

    let expected_dir = root.join("expected");
    let mut failed = Vec::new();
    for (name, list) in &cases {
        let json = list.to_json();
        let bin = binary(list);
        let json_path = expected_dir.join(format!("{name}.json"));
        let bin_path = expected_dir.join(format!("{name}.bin"));
        if bless {
            fs::write(&json_path, &json).unwrap();
            fs::write(&bin_path, &bin).unwrap();
            eprintln!("  wrote {name}");
            continue;
        }
        match fs::read_to_string(&json_path) {
            Err(_) => failed.push(format!("{name}.json: missing (bless)")),
            Ok(expected) if expected != json => failed.push(format!("{name}.json: {}", first_diff(&expected, &json))),
            Ok(_) => {}
        }
        if fs::read(&bin_path).ok().as_deref() != Some(bin.as_slice()) {
            failed.push(format!("{name}.bin: differs or is missing"));
        }
    }
    assert!(failed.is_empty(), "{} of {} goldens failed:\n  {}", failed.len(), cases.len(), failed.join("\n  "));
}
