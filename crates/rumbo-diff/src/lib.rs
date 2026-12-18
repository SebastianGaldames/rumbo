//! Line and word diffs. Pure logic, no UI.

use similar::{ChangeTag, TextDiff};

/// What happened to a piece of text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Same,
    Removed,
    Added,
}

impl From<ChangeTag> for Kind {
    fn from(tag: ChangeTag) -> Self {
        match tag {
            ChangeTag::Equal => Kind::Same,
            ChangeTag::Delete => Kind::Removed,
            ChangeTag::Insert => Kind::Added,
        }
    }
}

/// One line of a line diff, without its line ending.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub kind: Kind,
    /// 1-based line number in the old text (`None` for added lines).
    pub old: Option<usize>,
    /// 1-based line number in the new text (`None` for removed lines).
    pub new: Option<usize>,
    pub text: String,
}

/// A run of text in a word diff. Whitespace is kept so the pieces join back
/// into the original strings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Span {
    pub kind: Kind,
    pub text: String,
}

/// Line-by-line diff of two texts.
pub fn lines(old: &str, new: &str) -> Vec<Line> {
    TextDiff::from_lines(old, new)
        .iter_all_changes()
        .map(|c| Line {
            kind: c.tag().into(),
            old: c.old_index().map(|i| i + 1),
            new: c.new_index().map(|i| i + 1),
            text: c.value().trim_end_matches(['\n', '\r']).to_string(),
        })
        .collect()
}

/// Word-level diff of two strings (usually one removed and one added line).
/// Neighbouring pieces of the same kind are merged.
pub fn words(old: &str, new: &str) -> Vec<Span> {
    let mut spans: Vec<Span> = Vec::new();
    for change in TextDiff::from_words(old, new).iter_all_changes() {
        let kind = change.tag().into();
        match spans.last_mut() {
            Some(last) if last.kind == kind => last.text.push_str(change.value()),
            _ => spans.push(Span {
                kind,
                text: change.value().to_string(),
            }),
        }
    }
    spans
}

/// One line of a diff with its word-level pieces. Lines that were only
/// added or removed carry one span; a changed line paired with its new
/// version carries the words that changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RichLine {
    pub kind: Kind,
    pub old: Option<usize>,
    pub new: Option<usize>,
    /// Pieces of the line. Inside a removed or added line, `Same` pieces are
    /// the words that did not change.
    pub spans: Vec<Span>,
}

impl RichLine {
    /// The whole line text.
    pub fn text(&self) -> String {
        self.spans.iter().map(|s| s.text.as_str()).collect()
    }
}

/// A row of a diff ready to show: a line, or a run of unchanged lines that
/// are hidden.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Row {
    Line(RichLine),
    /// This many unchanged lines are not shown.
    Skipped(usize),
}

/// Below this share of unchanged characters, a changed line is shown whole
/// instead of word by word (the words would be noise).
const MIN_SIMILARITY: f32 = 0.35;

/// Line diff where each removed line followed by an added line is compared
/// word by word.
pub fn rich(old: &str, new: &str) -> Vec<RichLine> {
    enrich(&lines(old, new))
}

/// Adds word-level pieces to a line diff (for example one block of a diff
/// read from `git`): each run of removed lines followed by added lines is
/// compared word by word.
pub fn enrich(plain: &[Line]) -> Vec<RichLine> {
    let mut out: Vec<RichLine> = Vec::with_capacity(plain.len());
    let mut i = 0;
    while i < plain.len() {
        if plain[i].kind != Kind::Removed {
            out.push(whole(&plain[i]));
            i += 1;
            continue;
        }
        let removed_start = i;
        while i < plain.len() && plain[i].kind == Kind::Removed {
            i += 1;
        }
        let added_start = i;
        while i < plain.len() && plain[i].kind == Kind::Added {
            i += 1;
        }
        let removed = &plain[removed_start..added_start];
        let added = &plain[added_start..i];
        let pairs = removed.len().min(added.len());
        let mut removed_rich: Vec<RichLine> = removed.iter().map(whole).collect();
        let mut added_rich: Vec<RichLine> = added.iter().map(whole).collect();
        for n in 0..pairs {
            let spans = words(&removed[n].text, &added[n].text);
            let same: usize = spans
                .iter()
                .filter(|s| s.kind == Kind::Same && !s.text.trim().is_empty())
                .map(|s| s.text.len())
                .sum();
            let longest = removed[n].text.len().max(added[n].text.len()).max(1);
            if (same as f32 / longest as f32) < MIN_SIMILARITY {
                continue;
            }
            removed_rich[n].spans = side(&spans, Kind::Removed);
            added_rich[n].spans = side(&spans, Kind::Added);
        }
        out.extend(removed_rich);
        out.extend(added_rich);
    }
    out
}

fn whole(line: &Line) -> RichLine {
    RichLine {
        kind: line.kind,
        old: line.old,
        new: line.new,
        spans: vec![Span {
            kind: if line.kind == Kind::Same {
                Kind::Same
            } else {
                line.kind
            },
            text: line.text.clone(),
        }],
    }
}

/// The pieces of a word diff that belong to one side.
fn side(spans: &[Span], keep: Kind) -> Vec<Span> {
    spans
        .iter()
        .filter(|s| s.kind == Kind::Same || s.kind == keep)
        .cloned()
        .collect()
}

/// Keeps `context` unchanged lines around each change and folds the rest
/// into [`Row::Skipped`]. Lines missing from the input (between the blocks
/// of a partial diff, where line numbers jump) count as skipped too.
pub fn with_context(lines: Vec<RichLine>, context: usize) -> Vec<Row> {
    let n = lines.len();
    let mut keep = vec![false; n];
    for (i, line) in lines.iter().enumerate() {
        if line.kind != Kind::Same {
            let from = i.saturating_sub(context);
            let to = (i + context + 1).min(n);
            keep[from..to].iter_mut().for_each(|k| *k = true);
        }
    }
    let mut rows = Vec::new();
    let mut skipped = 0;
    let mut prev_old: Option<usize> = None;
    for (line, keep) in lines.into_iter().zip(keep) {
        if let Some(old) = line.old {
            if let Some(prev) = prev_old
                && old > prev + 1
            {
                skipped += old - prev - 1;
            }
            prev_old = Some(old);
        }
        if keep {
            if skipped > 0 {
                rows.push(Row::Skipped(skipped));
                skipped = 0;
            }
            rows.push(Row::Line(line));
        } else {
            skipped += 1;
        }
    }
    if skipped > 0 {
        rows.push(Row::Skipped(skipped));
    }
    rows
}

/// Counts added and removed lines.
pub fn stats(lines: &[RichLine]) -> (usize, usize) {
    lines.iter().fold((0, 0), |(a, r), l| match l.kind {
        Kind::Added => (a + 1, r),
        Kind::Removed => (a, r + 1),
        Kind::Same => (a, r),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn join(spans: &[Span], keep: Kind) -> String {
        spans
            .iter()
            .filter(|s| s.kind == Kind::Same || s.kind == keep)
            .map(|s| s.text.as_str())
            .collect()
    }

    #[test]
    fn equal_texts_have_only_same_lines() {
        let d = lines("a\nb\n", "a\nb\n");
        assert_eq!(d.len(), 2);
        assert!(d.iter().all(|l| l.kind == Kind::Same));
        assert_eq!((d[1].old, d[1].new), (Some(2), Some(2)));
    }

    #[test]
    fn line_diff_marks_changes_and_numbers() {
        let d = lines("one\ntwo\nthree\n", "one\n2\nthree\nfour\n");
        let kinds: Vec<_> = d.iter().map(|l| (l.kind, l.text.as_str())).collect();
        assert_eq!(
            kinds,
            [
                (Kind::Same, "one"),
                (Kind::Removed, "two"),
                (Kind::Added, "2"),
                (Kind::Same, "three"),
                (Kind::Added, "four"),
            ]
        );
        assert_eq!((d[1].old, d[1].new), (Some(2), None));
        assert_eq!((d[2].old, d[2].new), (None, Some(2)));
        assert_eq!(d[4].new, Some(4));
    }

    #[test]
    fn line_diff_handles_crlf_and_empty() {
        assert!(lines("", "").is_empty());
        let d = lines("a\r\n", "a\r\nb\r\n");
        assert_eq!(d[0].text, "a");
        assert_eq!((d[1].kind, d[1].text.as_str()), (Kind::Added, "b"));
    }

    #[test]
    fn word_diff_finds_the_changed_word() {
        let old = "let total = price * 2;";
        let new = "let total = price * 3;";
        let d = words(old, new);
        assert!(d.contains(&Span {
            kind: Kind::Removed,
            text: "2;".into()
        }));
        assert!(d.contains(&Span {
            kind: Kind::Added,
            text: "3;".into()
        }));
        assert_eq!(
            d[0],
            Span {
                kind: Kind::Same,
                text: "let total = price * ".into()
            }
        );
        assert_eq!(join(&d, Kind::Removed), old);
        assert_eq!(join(&d, Kind::Added), new);
    }

    #[test]
    fn word_diff_of_unrelated_strings() {
        let d = words("hello", "bye");
        assert_eq!(join(&d, Kind::Removed), "hello");
        assert_eq!(join(&d, Kind::Added), "bye");
        assert!(d.iter().all(|s| s.kind != Kind::Same));
    }

    #[test]
    fn rich_pairs_changed_lines_word_by_word() {
        let d = rich("a\nlet x = 1;\nb\n", "a\nlet x = 2;\nb\n");
        assert_eq!(d.len(), 4);
        assert_eq!(d[1].kind, Kind::Removed);
        assert_eq!(d[2].kind, Kind::Added);
        assert!(d[1].spans.iter().any(|s| s.kind == Kind::Same));
        assert!(
            d[2].spans
                .iter()
                .any(|s| s.kind == Kind::Added && s.text.contains('2'))
        );
        assert_eq!(d[1].text(), "let x = 1;");
        assert_eq!(d[2].text(), "let x = 2;");
    }

    #[test]
    fn rich_keeps_unrelated_lines_whole() {
        let d = rich("completely different\n", "nothing alike here\n");
        assert_eq!(d.len(), 2);
        assert_eq!(d[0].spans.len(), 1);
        assert_eq!(d[0].spans[0].kind, Kind::Removed);
        assert_eq!(d[1].spans[0].kind, Kind::Added);
    }

    #[test]
    fn rich_handles_uneven_blocks() {
        let d = rich("x = 1\ny = 2\n", "x = 3\n");
        let kinds: Vec<Kind> = d.iter().map(|l| l.kind).collect();
        assert_eq!(kinds, [Kind::Removed, Kind::Removed, Kind::Added]);
        assert_eq!(stats(&d), (1, 2));
    }

    #[test]
    fn context_folds_far_unchanged_lines() {
        let old: String = (1..=20).map(|i| format!("{i}\n")).collect();
        let new = old.replace("10\n", "ten\n");
        let rows = with_context(rich(&old, &new), 2);
        assert_eq!(rows.first(), Some(&Row::Skipped(7)));
        assert_eq!(rows.last(), Some(&Row::Skipped(8)));
        let shown = rows.iter().filter(|r| matches!(r, Row::Line(_))).count();
        assert_eq!(shown, 6);
        assert!(with_context(rich("a\n", "a\n"), 3) == [Row::Skipped(1)]);
    }

    #[test]
    fn gaps_between_blocks_are_skipped() {
        let line = |kind, old: Option<usize>, new: Option<usize>| Line {
            kind,
            old,
            new,
            text: String::new(),
        };
        // Two blocks of a partial diff: lines 1-2, then 10-11.
        let lines = enrich(&[
            line(Kind::Same, Some(1), Some(1)),
            line(Kind::Removed, Some(2), None),
            line(Kind::Same, Some(10), Some(9)),
            line(Kind::Added, None, Some(10)),
        ]);
        let rows = with_context(lines, 3);
        assert_eq!(rows[2], Row::Skipped(7));
        assert_eq!(rows.len(), 5);
    }
}
