//! The draw list of an SVG file as JSON: `cargo run --example dump -- file.svg [width height]`.

use anycanvas::{DrawList, Svg};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(file) = args.first() else {
        eprintln!("usage: dump file.svg [width height]");
        std::process::exit(2);
    };
    let markup = std::fs::read(file).unwrap_or_else(|e| panic!("{file}: {e}"));
    let Some(svg) = Svg::parse(&markup) else {
        eprintln!("{file}: no SVG with a size");
        std::process::exit(1);
    };
    let side = |i: usize| args.get(i).and_then(|s| s.parse().ok()).unwrap_or(0.0);
    let mut list = DrawList::new();
    svg.draw(&mut list, side(1), side(2), None);
    print!("{}", list.to_json());
}
