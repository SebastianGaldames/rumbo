//! The card key in commit messages, written as the repository's history
//! does: `Fix x (WEB-1)`, `WEB-1: Fix x`, `fix(WEB-1): x`... An AI never
//! writes it: Rumbo puts the right one.

use std::collections::HashMap;

use rumbo_core::tasks::find_key;

/// How the key goes in a summary: a text with `{key}` in it, and where.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub enum Style {
    /// The history has no keys.
    #[default]
    None,
    /// `{key}:`, `[{key}]`, `{key} -`.
    Before(String),
    /// `({key})`.
    After(String),
    /// `fix(WEB-1): x`.
    Scope,
}

impl Style {
    /// The usual one in these summaries. A few loose keys are not a habit.
    pub fn of<'a>(summaries: impl Iterator<Item = &'a str>, projects: &[String]) -> Self {
        let mut all = 0;
        let mut seen: HashMap<Self, usize> = HashMap::new();
        for summary in summaries {
            all += 1;
            if let Some(style) = Self::in_one(summary, projects) {
                *seen.entry(style).or_default() += 1;
            }
        }
        let most = seen.into_iter().max_by_key(|(_, n)| *n);
        most.filter(|(_, n)| n * 4 >= all)
            .map(|(style, _)| style)
            .unwrap_or_default()
    }

    fn in_one(summary: &str, projects: &[String]) -> Option<Self> {
        let mut words: Vec<&str> = summary.split_whitespace().collect();
        // The pull request's number, added when it was merged.
        if words.len() > 1 && words.last().is_some_and(|w| w.starts_with("(#")) {
            words.pop();
        }
        // The word with `{key}` in place of its key.
        let mark = |word: &str| {
            let bare = word.trim_matches(|c: char| !c.is_ascii_alphanumeric());
            let key = find_key(bare, projects)?;
            (key.len() == bare.len()).then(|| word.replace(bare, "{key}"))
        };
        let (first, last) = (*words.first()?, *words.last()?);
        if let Some(mut text) = mark(first) {
            if words.get(1) == Some(&"-") {
                text.push_str(" -");
            }
            return Some(Self::Before(text));
        }
        if let Some((kind, key)) = first.split_once('(')
            && !kind.is_empty()
            && first.ends_with(':')
            && mark(key).is_some()
        {
            return Some(Self::Scope);
        }
        mark(last).map(Self::After)
    }

    /// The summary with the key, once.
    pub fn put(&self, summary: &str, key: &str) -> String {
        let summary = summary.trim();
        if summary.is_empty() || has(summary, key) {
            return summary.to_string();
        }
        match self {
            Self::None => summary.to_string(),
            Self::Before(text) => format!("{} {summary}", text.replace("{key}", key)),
            Self::After(text) => format!("{summary} {}", text.replace("{key}", key)),
            Self::Scope => match summary.split_once(':') {
                Some((kind, rest)) if kind.chars().all(char::is_alphanumeric) => {
                    format!("{kind}({key}):{rest}")
                }
                _ => format!("{summary} ({key})"),
            },
        }
    }

    /// The summary without the key [`Self::put`] gave it.
    pub fn take(&self, summary: &str, key: &str) -> String {
        let text = match self {
            Self::None => return summary.to_string(),
            Self::Before(text) => {
                let text = text.replace("{key}", key);
                let rest = summary.trim_start().strip_prefix(&text);
                return rest.map_or(summary, str::trim_start).to_string();
            }
            Self::After(text) => text.replace("{key}", key),
            Self::Scope => format!("({key})"),
        };
        if *self == Self::Scope && summary.contains(&format!("{text}:")) {
            return summary.replacen(&text, "", 1);
        }
        let rest = summary.trim_end().strip_suffix(&text);
        rest.map_or(summary, str::trim_end).to_string()
    }
}

/// Whether the key is there on its own: `WEB-1` is not in `WEB-12`.
fn has(summary: &str, key: &str) -> bool {
    summary
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '-')
        .any(|word| word.eq_ignore_ascii_case(key))
}

#[cfg(test)]
mod tests {
    use super::Style;

    fn of(all: &[&str]) -> Style {
        Style::of(all.iter().copied(), &[])
    }

    #[test]
    fn learns_the_style_and_writes_it() {
        for (one, written) in [
            ("Fix x (WEB-1)", "Add y (WEB-12)"),
            ("Fix x (WEB-1) (#7)", "Add y (WEB-12)"),
            ("WEB-1: Fix x", "WEB-12: Add y"),
            ("[WEB-1] Fix x", "[WEB-12] Add y"),
            ("WEB-1 - Fix x", "WEB-12 - Add y"),
            ("WEB-1 Fix x", "WEB-12 Add y"),
        ] {
            let style = of(&[one, "Other"]);
            assert_eq!(style.put("Add y", "WEB-12"), written, "{one}");
            assert_eq!(style.put(written, "WEB-12"), written);
            assert_eq!(style.take(written, "WEB-12"), "Add y");
        }
        let scope = of(&["fix(WEB-1): x"]);
        assert_eq!(scope.put("feat: y", "WEB-2"), "feat(WEB-2): y");
        assert_eq!(scope.take("feat(WEB-2): y", "WEB-2"), "feat: y");
        assert_eq!(scope.take(&scope.put("Add y", "WEB-2"), "WEB-2"), "Add y");
    }

    #[test]
    fn no_habit_no_key() {
        assert_eq!(of(&[]), Style::None);
        assert_eq!(of(&["a", "b", "c", "d", "e (WEB-1)"]), Style::None);
        assert_eq!(of(&["feat(ui): x", "Fix (again)"]), Style::None);
        assert_eq!(Style::None.put("Add y", "WEB-1"), "Add y");
        // Another card's number that starts the same.
        let style = of(&["x (WEB-1)"]);
        assert_eq!(style.put("After WEB-12", "WEB-1"), "After WEB-12 (WEB-1)");
    }
}
