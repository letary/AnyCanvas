//! As much XML as an SVG file needs, forgiving of the rest: a truncated or malformed document yields
//! what came before the damage.

use std::borrow::Cow;

pub(super) enum Event<'a> {
    Open { name: &'a str, attrs: Vec<(&'a str, Cow<'a, str>)>, empty: bool },
    Close(&'a str),
    /// Character data, entities not decoded ([`decode`]).
    Text(&'a str),
    /// The inside of a CDATA section: as it is.
    Raw(&'a str),
}

/// A clone goes on from the same place.
#[derive(Clone)]
pub(super) struct Events<'a> {
    rest: &'a str,
    /// A quote that nothing closes was met: from there on a tag ends at the first `>`.
    ignore_quotes: bool,
}

impl<'a> Events<'a> {
    pub fn new(markup: &'a str) -> Events<'a> {
        Events { rest: markup, ignore_quotes: false }
    }

    /// How much of the document is left: names a place in it.
    pub fn left(&self) -> usize {
        self.rest.len()
    }

    /// Consumes up to `end` and past it; what was before it. None, and the document is over, when it
    /// is not there.
    fn until(&mut self, end: &str) -> Option<&'a str> {
        let Some((inside, rest)) = self.rest.split_once(end) else {
            self.rest = "";
            return None;
        };
        self.rest = rest;
        Some(inside)
    }

    /// The inside of a tag whose `<` is consumed.
    fn tag(&mut self) -> Option<&'a str> {
        if !self.ignore_quotes {
            let mut quote = None;
            for (i, c) in self.rest.bytes().enumerate() {
                match (quote, c) {
                    (Some(q), _) if q == c => quote = None,
                    (Some(_), _) => {}
                    (None, b'"' | b'\'') => quote = Some(c),
                    (None, b'>') => {
                        let tag = &self.rest[..i];
                        self.rest = &self.rest[i + 1..];
                        return Some(tag);
                    }
                    _ => {}
                }
            }
            self.ignore_quotes = quote.is_some();
        }
        self.until(">")
    }

    /// `<!DOCTYPE …>`, whose internal subset has declarations with a `>` of their own.
    fn declaration(&mut self) -> Option<()> {
        let end = self.rest.find(['>', '[']).unwrap_or(self.rest.len());
        if self.rest[end..].starts_with('[') {
            self.until("]")?;
        }
        self.until(">").map(|_| ())
    }
}

impl<'a> Iterator for Events<'a> {
    type Item = Event<'a>;

    fn next(&mut self) -> Option<Event<'a>> {
        loop {
            if self.rest.is_empty() {
                return None;
            }
            let Some(markup) = self.rest.strip_prefix('<') else {
                let (text, rest) = self.rest.split_at(self.rest.find('<').unwrap_or(self.rest.len()));
                self.rest = rest;
                return Some(Event::Text(text));
            };
            self.rest = markup;
            if let Some(rest) = markup.strip_prefix("!--") {
                self.rest = rest;
                self.until("-->")?;
            } else if let Some(rest) = markup.strip_prefix("![CDATA[") {
                self.rest = rest;
                return self.until("]]>").map(Event::Raw);
            } else if markup.starts_with('!') {
                self.declaration()?;
            } else if markup.starts_with('?') {
                self.until("?>")?;
            } else if let Some(rest) = markup.strip_prefix('/') {
                self.rest = rest;
                return self.until(">").map(|name| Event::Close(local(name.trim_ascii())));
            } else {
                let tag = self.tag()?;
                let (tag, empty) = match tag.strip_suffix('/') {
                    Some(t) => (t, true),
                    None => (tag, false),
                };
                let (name, attrs) = tag.split_at(tag.find(|c: char| c.is_ascii_whitespace()).unwrap_or(tag.len()));
                return Some(Event::Open { name: local(name), attrs: attributes(attrs), empty });
            }
        }
    }
}

/// `svg:path` is `path`; another vocabulary's element keeps its prefix.
fn local(name: &str) -> &str {
    name.strip_prefix("svg:").unwrap_or(name)
}

fn attributes(mut s: &str) -> Vec<(&str, Cow<'_, str>)> {
    let mut out = Vec::new();
    while let Some((name, rest)) = s.split_once('=') {
        // `a b="c"`: a name with no value is dropped.
        let name = name.split_ascii_whitespace().next_back().unwrap_or("");
        let rest = rest.trim_ascii_start();
        let Some(quote) = rest.chars().next().filter(|c| matches!(c, '"' | '\'')) else {
            // An unquoted value is no XML: the attribute is skipped.
            s = rest.split_once(|c: char| c.is_ascii_whitespace()).map_or("", |(_, r)| r);
            continue;
        };
        let Some((value, rest)) = rest[1..].split_once(quote) else { break };
        if !name.is_empty() {
            out.push((name, decode(value)));
        }
        s = rest;
    }
    out
}

/// Character and predefined entities decoded; an unknown one stays as written.
pub(super) fn decode(s: &str) -> Cow<'_, str> {
    if !s.contains('&') {
        return Cow::Borrowed(s);
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        // The longest one, `&#1114111;`, has its `;` at 9.
        let end = rest.bytes().take(12).position(|b| b == b';');
        match end.and_then(|end| Some((entity(&rest[1..end])?, end))) {
            Some((c, end)) => {
                out.push(c);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    Cow::Owned(out)
}

fn entity(name: &str) -> Option<char> {
    Some(match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        _ => {
            let code = name.strip_prefix('#')?;
            let code = match code.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16),
                None => code.parse(),
            };
            char::from_u32(code.ok()?)?
        }
    })
}
