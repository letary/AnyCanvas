//! A path in the draw list's own form: verb words and coordinates (spec/draw.h "path").

use crate::spec::PathVerb;
use crate::types::Matrix;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Path {
    words: Vec<f32>,
    /// The current point: the last one added, the subpath's start after a close.
    current: Option<(f32, f32)>,
    start: (f32, f32),
    /// The last verb is a CLOSE (its word alone would not tell it from a coordinate).
    closed: bool,
}

impl Path {
    pub fn words(&self) -> &[f32] {
        &self.words
    }

    pub fn is_empty(&self) -> bool {
        self.words.is_empty()
    }

    pub fn current(&self) -> Option<(f32, f32)> {
        self.current
    }

    pub fn clear(&mut self) {
        self.begin_at(None);
    }

    /// Empties the path and gives it a current point that is no verb of its own: the next verb
    /// connects from there (a piece of a longer path, authored apart).
    pub(crate) fn begin_at(&mut self, current: Option<(f32, f32)>) {
        self.words.clear();
        self.current = current;
        self.closed = false;
    }

    pub fn move_to(&mut self, x: f32, y: f32) {
        self.words.extend([PathVerb::Move as u8 as f32, x, y]);
        self.current = Some((x, y));
        self.start = (x, y);
        self.closed = false;
    }

    /// Canvas2D: a path with no current point starts at the first one it is given.
    pub fn line_to(&mut self, x: f32, y: f32) {
        if self.current.is_none() {
            return self.move_to(x, y);
        }
        self.words.extend([PathVerb::Line as u8 as f32, x, y]);
        self.current = Some((x, y));
        self.closed = false;
    }

    pub fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        if self.current.is_none() {
            self.move_to(cx, cy);
        }
        self.words.extend([PathVerb::Quad as u8 as f32, cx, cy, x, y]);
        self.current = Some((x, y));
        self.closed = false;
    }

    pub fn cubic_to(&mut self, c1x: f32, c1y: f32, c2x: f32, c2y: f32, x: f32, y: f32) {
        if self.current.is_none() {
            self.move_to(c1x, c1y);
        }
        self.words.extend([PathVerb::Cubic as u8 as f32, c1x, c1y, c2x, c2y, x, y]);
        self.current = Some((x, y));
        self.closed = false;
    }

    /// Closing a closed subpath again adds nothing.
    pub fn close(&mut self) {
        if self.current.is_none() || self.closed {
            return;
        }
        self.words.push(PathVerb::Close as u8 as f32);
        self.current = Some(self.start);
        self.closed = true;
    }

    /// The verbs with their coordinates, in order.
    pub fn segments(&self) -> Segments<'_> {
        Segments { words: &self.words }
    }

    /// Appends a piece authored apart, its points through `m`: subpaths of its own, or ([`begin_at`])
    /// a continuation of the current one.
    ///
    /// [`begin_at`]: Path::begin_at
    pub(crate) fn append(&mut self, piece: &Path, m: &Matrix) {
        if piece.is_empty() {
            return;
        }
        self.words.reserve(piece.words.len());
        for (verb, p) in piece.segments() {
            self.words.push(verb as u8 as f32);
            for &[x, y] in p.as_chunks::<2>().0 {
                let (x, y) = m.apply(x, y);
                self.words.extend([x, y]);
            }
        }
        // The first word is a verb: a piece with subpaths of its own begins with a MOVE.
        if piece.words[0] == PathVerb::Move as u8 as f32 {
            self.start = m.apply(piece.start.0, piece.start.1);
        }
        self.closed = piece.closed;
        self.current = if piece.closed { Some(self.start) } else { piece.current.map(|(x, y)| m.apply(x, y)) };
    }

    /// Every point through `m`, in place.
    pub fn transform(&mut self, m: &Matrix) {
        let mut i = 0;
        while i < self.words.len() {
            let Some(n) = PathVerb::from_word(self.words[i]).map(coords) else { break };
            for xy in self.words[i + 1..i + 1 + n].as_chunks_mut::<2>().0 {
                let [x, y] = *xy;
                (xy[0], xy[1]) = m.apply(x, y);
            }
            i += 1 + n;
        }
        self.current = self.current.map(|(x, y)| m.apply(x, y));
        self.start = m.apply(self.start.0, self.start.1);
    }
}

/// How many coordinates follow a verb.
pub(crate) fn coords(verb: PathVerb) -> usize {
    match verb {
        PathVerb::Move | PathVerb::Line => 2,
        PathVerb::Quad => 4,
        PathVerb::Cubic => 6,
        PathVerb::Close => 0,
    }
}

#[derive(Clone)]
pub struct Segments<'a> {
    words: &'a [f32],
}

impl<'a> Segments<'a> {
    /// The verbs of path words read back from a list: ends at the first malformed one.
    pub fn of(words: &'a [f32]) -> Segments<'a> {
        Segments { words }
    }
}

impl<'a> Iterator for Segments<'a> {
    type Item = (PathVerb, &'a [f32]);

    fn next(&mut self) -> Option<Self::Item> {
        let (&w, rest) = self.words.split_first()?;
        let verb = PathVerb::from_word(w)?;
        let (p, rest) = rest.split_at_checked(coords(verb))?;
        self.words = rest;
        Some((verb, p))
    }
}
