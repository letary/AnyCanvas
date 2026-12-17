//! The CSS font shorthand, resolved as a canvas resolves `ctx.font`.

use crate::types::Font;

impl Font {
    /// `[italic|oblique] [normal|bold|bolder|lighter|1..1000] <size>(px|pt|em|rem|%)[/line-height]
    /// <family>[, …]` → the first family, unquoted. Never fails: what is missing or unparsable keeps
    /// the default of `10px sans-serif`.
    pub fn parse(css: &str) -> Font {
        let mut font = Font::default();
        let bytes = css.as_bytes();
        let mut pos = 0;
        // The keywords and the size; the family starts at the first token that is neither.
        loop {
            while bytes.get(pos).is_some_and(u8::is_ascii_whitespace) {
                pos += 1;
            }
            let end = bytes[pos..].iter().position(u8::is_ascii_whitespace).map_or(bytes.len(), |n| pos + n);
            let token = &css[pos..end];
            if token.is_empty() || token.starts_with(['"', '\'']) {
                break;
            }
            if let Some((v, integer, rest)) = number(token) {
                // "16px/20px": the line height is ignored.
                let (unit, line_height) = rest.split_once('/').map_or((rest, None), |(u, l)| (u, Some(l)));
                if unit.is_empty() && line_height.is_none() && integer && (1.0..=1000.0).contains(&v) {
                    font.weight = v as i32;
                    pos = end;
                    continue;
                }
                let px = match unit.to_ascii_lowercase().as_str() {
                    "" | "px" => v,
                    "pt" => v * 4.0 / 3.0,
                    "em" | "rem" => v * 16.0,
                    "%" => v * 0.16,
                    // Not a size: the family starts here.
                    _ => break,
                };
                if px > 0.0 && px.is_finite() {
                    font.size = px;
                }
                pos = end;
                break;
            }
            match token.to_ascii_lowercase().as_str() {
                "italic" | "oblique" => font.italic = true,
                "bold" | "bolder" => font.weight = 700,
                "lighter" => font.weight = 300,
                "normal" | "small-caps" | "ultra-condensed" | "condensed" | "expanded" => {}
                _ => break,
            }
            pos = end;
        }
        let family = first_family(&css[pos..]);
        let family = family.trim_ascii();
        if !family.is_empty() {
            font.family = family.into();
        }
        font
    }
}

/// The leading number of a token: its value, whether it is written as an integer, and the rest.
fn number(token: &str) -> Option<(f32, bool, &str)> {
    let b = token.as_bytes();
    let digits = |from: usize| b.get(from..).map_or(0, |s| s.iter().take_while(|c| c.is_ascii_digit()).count());
    let mut i = usize::from(matches!(b.first(), Some(b'+' | b'-')));
    let int = digits(i);
    i += int;
    let mut integer = true;
    let mut mantissa = int;
    if b.get(i) == Some(&b'.') {
        let frac = digits(i + 1);
        if int + frac > 0 {
            i += 1 + frac;
            mantissa += frac;
            integer = false;
        }
    }
    if mantissa == 0 {
        return None;
    }
    if matches!(b.get(i), Some(b'e' | b'E')) {
        let at = i + 1 + usize::from(matches!(b.get(i + 1), Some(b'+' | b'-')));
        let exp = digits(at);
        if exp > 0 {
            i = at + exp;
            integer = false;
        }
    }
    let v = token[..i].parse().ok()?;
    Some((v, integer, &token[i..]))
}

/// The first family of a list, unquoted, its whitespace runs collapsed. A comma inside quotes is
/// part of the name.
fn first_family(list: &str) -> String {
    let mut out = String::new();
    let mut quote = None;
    let mut space = false;
    for c in list.chars() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => out.push(c),
            None => match c {
                '"' | '\'' => quote = Some(c),
                ',' => break,
                c if c.is_ascii_whitespace() => space = !out.is_empty(),
                c => {
                    if space {
                        out.push(' ');
                        space = false;
                    }
                    out.push(c);
                }
            },
        }
        // Words around a quoted part are joined by one space too.
        if quote.is_some() && space {
            out.push(' ');
            space = false;
        }
    }
    out
}
