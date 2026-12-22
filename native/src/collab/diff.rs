//! Word-level differences between two texts, in byte offsets, and a tracker that keeps
//! where someone else's edits landed while the text keeps changing.
//!
//! The diff trims what the texts share at both ends, then aligns the words in between by
//! their longest common subsequence. Past `MAX_CELLS` comparisons the middle is treated as
//! replaced whole, which is what a full rewrite is anyway.

use std::ops::Range;

const MAX_CELLS: usize = 4_000_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Op {
    /// Unchanged: this range of the old text is this range of the new.
    Same(Range<usize>, Range<usize>),
    /// This range of the old text is gone; it stood at this offset of the new.
    Removed(Range<usize>, usize),
    /// This range of the new text is new; it stands at this offset of the old.
    Added(usize, Range<usize>),
}

/// Words, runs of spaces, and single other characters, as byte ranges.
fn tokens(s: &str) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut start = None::<(usize, u8)>;
    let class = |c: char| {
        if c.is_alphanumeric() || c == '\'' || c == '\u{2019}' {
            1
        } else if c.is_whitespace() {
            2
        } else {
            0
        }
    };
    for (i, c) in s.char_indices() {
        let k = class(c);
        match start {
            Some((_, open)) if open == k && k != 0 => {}
            Some((at, _)) => {
                out.push(at..i);
                start = Some((i, k));
            }
            None => start = Some((i, k)),
        }
    }
    if let Some((at, _)) = start {
        out.push(at..s.len());
    }
    out
}

/// The operations that turn `old` into `new`, in order, covering both texts.
pub fn diff(old: &str, new: &str) -> Vec<Op> {
    let (a, b) = (tokens(old), tokens(new));
    let word = |s: &str, r: &Range<usize>| s[r.clone()].to_string();
    let mut head = 0;
    while head < a.len() && head < b.len() && old[a[head].clone()] == new[b[head].clone()] {
        head += 1;
    }
    let mut tail = 0;
    while tail < a.len() - head
        && tail < b.len() - head
        && old[a[a.len() - 1 - tail].clone()] == new[b[b.len() - 1 - tail].clone()]
    {
        tail += 1;
    }
    let (am, bm) = (&a[head..a.len() - tail], &b[head..b.len() - tail]);
    let mut ops: Vec<Op> = Vec::new();
    let start = |v: &[Range<usize>], i: usize, len: usize| v.get(i).map_or(len, |r| r.start);
    let (old_mid, new_mid) = (start(&a, head, old.len()), start(&b, head, new.len()));
    if head > 0 {
        ops.push(Op::Same(0..old_mid, 0..new_mid));
    }
    if am.len() * bm.len() <= MAX_CELLS {
        let (n, m) = (am.len(), bm.len());
        let wa: Vec<String> = am.iter().map(|r| word(old, r)).collect();
        let wb: Vec<String> = bm.iter().map(|r| word(new, r)).collect();
        let mut lcs = vec![0u32; (n + 1) * (m + 1)];
        for i in (0..n).rev() {
            for j in (0..m).rev() {
                lcs[i * (m + 1) + j] = if wa[i] == wb[j] {
                    lcs[(i + 1) * (m + 1) + j + 1] + 1
                } else {
                    lcs[(i + 1) * (m + 1) + j].max(lcs[i * (m + 1) + j + 1])
                };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < n || j < m {
            if i < n && j < m && wa[i] == wb[j] {
                push(&mut ops, Op::Same(am[i].clone(), bm[j].clone()));
                i += 1;
                j += 1;
            } else if j < m && (i == n || lcs[i * (m + 1) + j + 1] >= lcs[(i + 1) * (m + 1) + j]) {
                let at = am.get(i).map_or(start(&a, a.len() - tail, old.len()), |r| r.start);
                push(&mut ops, Op::Added(at, bm[j].clone()));
                j += 1;
            } else {
                let at = bm.get(j).map_or(start(&b, b.len() - tail, new.len()), |r| r.start);
                push(&mut ops, Op::Removed(am[i].clone(), at));
                i += 1;
            }
        }
    } else {
        let (old_end, new_end) = (start(&a, a.len() - tail, old.len()), start(&b, b.len() - tail, new.len()));
        if old_end > old_mid {
            push(&mut ops, Op::Removed(old_mid..old_end, new_mid));
        }
        if new_end > new_mid {
            push(&mut ops, Op::Added(old_end, new_mid..new_end));
        }
    }
    if tail > 0 {
        let (o, n) = (a[a.len() - tail].start, b[b.len() - tail].start);
        push(&mut ops, Op::Same(o..old.len(), n..new.len()));
    }
    ops
}

/// Appends `op`, joining it to the last one when they continue each other.
fn push(ops: &mut Vec<Op>, op: Op) {
    match (ops.last_mut(), &op) {
        (Some(Op::Same(a, b)), Op::Same(c, d)) if a.end == c.start && b.end == d.start => {
            a.end = c.end;
            b.end = d.end;
        }
        (Some(Op::Added(_, a)), Op::Added(_, c)) if a.end == c.start => a.end = c.end,
        (Some(Op::Removed(a, _)), Op::Removed(c, _)) if a.end == c.start => a.end = c.end,
        _ => ops.push(op),
    }
}

/// Where byte `at` of the old text is in the new one.
pub fn carry(ops: &[Op], at: usize) -> usize {
    for op in ops {
        match op {
            Op::Same(o, n) if o.contains(&at) => return n.start + (at - o.start),
            Op::Removed(o, n) if o.contains(&at) => return *n,
            _ => {}
        }
    }
    ops.iter()
        .rev()
        .find_map(|op| match op {
            Op::Same(o, n) if o.end <= at => Some(n.end),
            _ => None,
        })
        .unwrap_or(0)
}

/// How many words `ops` added and removed.
pub fn counts(ops: &[Op], old: &str, new: &str) -> (usize, usize) {
    let words = |s: &str| s.split_whitespace().count();
    ops.iter().fold((0, 0), |(add, del), op| match op {
        Op::Added(_, r) => (add + words(&new[r.clone()]), del),
        Op::Removed(r, _) => (add, del + words(&old[r.clone()])),
        Op::Same(..) => (add, del),
    })
}

/// Someone else's edits in a text that keeps changing: the ranges they added, the points
/// where they removed something, and where their cursor is.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tracker {
    text: String,
    pub added: Vec<Range<usize>>,
    pub removed: Vec<usize>,
    pub caret: Option<usize>,
}

impl Tracker {
    pub fn new(text: &str) -> Tracker {
        Tracker { text: text.to_string(), ..Default::default() }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// Follows the text to `text` without counting the change as theirs.
    pub fn follow(&mut self, text: &str) {
        if text == self.text {
            return;
        }
        let ops = diff(&self.text, text);
        self.carry_through(&ops);
        self.text = text.to_string();
    }

    /// Records the change to `text` as theirs, and returns its words added and removed.
    pub fn theirs(&mut self, text: &str) -> (usize, usize) {
        let ops = diff(&self.text, text);
        let counted = counts(&ops, &self.text, text);
        self.carry_through(&ops);
        for op in &ops {
            match op {
                Op::Added(_, r) => {
                    let trimmed = trim(text, r.clone());
                    if !trimmed.is_empty() {
                        self.added.push(trimmed.clone());
                        self.caret = Some(trimmed.end);
                    }
                }
                Op::Removed(r, at) if !self.text[r.clone()].trim().is_empty() => {
                    self.removed.push(*at);
                    if !ops.iter().any(|o| matches!(o, Op::Added(..))) {
                        self.caret = Some(*at);
                    }
                }
                _ => {}
            }
        }
        self.added.sort_by_key(|r| r.start);
        self.added.dedup();
        self.removed.sort_unstable();
        self.removed.dedup();
        self.text = text.to_string();
        counted
    }

    fn carry_through(&mut self, ops: &[Op]) {
        self.added = self
            .added
            .iter()
            .map(|r| carry(ops, r.start)..carry(ops, r.end.saturating_sub(1)) + 1)
            .filter(|r| r.end > r.start)
            .collect();
        self.removed = self.removed.iter().map(|&p| carry(ops, p)).collect();
        self.caret = self.caret.map(|c| if c == 0 { 0 } else { carry(ops, c - 1) + 1 });
    }
}

/// `range` without the spaces at its ends.
fn trim(s: &str, range: Range<usize>) -> Range<usize> {
    let part = &s[range.clone()];
    let start = range.start + (part.len() - part.trim_start().len());
    let end = range.end - (part.len() - part.trim_end().len());
    start..end.max(start)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apply(old: &str, new: &str) -> String {
        let mut out = String::new();
        for op in diff(old, new) {
            match op {
                Op::Same(o, n) => {
                    assert_eq!(old[o.clone()], new[n.clone()]);
                    out.push_str(&new[n]);
                }
                Op::Added(_, n) => out.push_str(&new[n]),
                Op::Removed(..) => {}
            }
        }
        out
    }

    #[test]
    fn the_diff_rebuilds_the_new_text_and_finds_the_changed_words() {
        let (old, new) = ("The flats hold the light.", "The wide flats hold the morning light.");
        assert_eq!(apply(old, new), new);
        let added: Vec<&str> = diff(old, new)
            .into_iter()
            .filter_map(|op| if let Op::Added(_, r) = op { Some(new[r].trim()) } else { None })
            .collect();
        assert_eq!(added, vec!["wide", "morning"]);
        for (a, b) in [
            ("", "New text"),
            ("Old text", ""),
            ("same", "same"),
            ("a b c", "c b a"),
            ("Tide\u{2019}s edge", "Tide\u{2019}s bright edge"),
        ] {
            assert_eq!(apply(a, b), b, "{a:?} -> {b:?}");
        }
    }

    #[test]
    fn positions_are_carried_through_a_change() {
        let ops = diff("one two three", "zero one two three");
        assert_eq!(carry(&ops, 4), 9, "'two' moved right by 'zero '");
        let ops = diff("one two three", "one three");
        assert_eq!(carry(&ops, 5), 4, "inside a removed word lands where it was");
    }

    #[test]
    fn the_tracker_keeps_their_edits_in_place_while_the_writer_types() {
        let mut t = Tracker::new("The flats hold the light.");
        let (added, removed) = t.theirs("The flats hold the morning light.");
        assert_eq!((added, removed), (1, 0));
        assert_eq!(&t.text()[t.added[0].clone()], "morning");
        assert_eq!(t.caret, Some(t.added[0].end));

        t.follow("Wide: The flats hold the morning light.");
        assert_eq!(&t.text()[t.added[0].clone()], "morning", "kept in place after the writer typed before it");
        assert_eq!(&t.text()[t.caret.unwrap() - 7..t.caret.unwrap()], "morning");

        t.theirs("Wide: The flats hold the morning.");
        assert_eq!(t.removed.len(), 1, "where 'light' was");
    }
}
