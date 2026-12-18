//! A whole pull request diff (`gh pr diff`, `glab mr diff`) split into files.

use rumbo_diff::Kind as LineKind;

use crate::patch::{self, PatchBody};
use crate::read::MAX_DIFF_BYTES;
use crate::{ChangeKind, FileChange, FileDiff};

/// One file of a pull request with its diff.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrFile {
    pub change: FileChange,
    pub diff: FileDiff,
    pub added: usize,
    pub removed: usize,
}

/// Splits a unified diff of many files (`diff --git` sections) into files.
pub fn split_diff(text: &str) -> Vec<PrFile> {
    let mut sections: Vec<String> = Vec::new();
    for line in text.split_inclusive('\n') {
        if line.starts_with("diff --git ") || sections.is_empty() {
            sections.push(String::new());
        }
        if let Some(last) = sections.last_mut() {
            last.push_str(line);
        }
    }
    sections
        .iter()
        .filter(|s| s.starts_with("diff --git ") || s.contains("\n+++ ") || s.starts_with("--- "))
        .filter_map(|s| file_of(s))
        .collect()
}

fn unquote(path: &str) -> String {
    let p = path.trim();
    let p = p
        .strip_prefix('"')
        .and_then(|p| p.strip_suffix('"'))
        .unwrap_or(p);
    p.to_string()
}

fn strip_side(path: &str) -> Option<String> {
    let p = unquote(path);
    if p == "/dev/null" {
        return None;
    }
    Some(
        p.strip_prefix("a/")
            .or_else(|| p.strip_prefix("b/"))
            .unwrap_or(&p)
            .to_string(),
    )
}

fn file_of(section: &str) -> Option<PrFile> {
    let mut old: Option<String> = None;
    let mut new: Option<String> = None;
    let mut rename_from = None;
    let mut rename_to = None;
    let mut kind = ChangeKind::Modified;
    let mut first = None;
    for line in section.lines() {
        if line.starts_with("@@") {
            break;
        }
        if let Some(rest) = line.strip_prefix("diff --git ") {
            // `a/x b/x`: split in the middle when both halves match.
            first = split_git_header(rest);
        } else if line.starts_with("new file mode") {
            kind = ChangeKind::Added;
        } else if line.starts_with("deleted file mode") {
            kind = ChangeKind::Deleted;
        } else if let Some(p) = line.strip_prefix("rename from ") {
            rename_from = Some(unquote(p));
        } else if let Some(p) = line.strip_prefix("rename to ") {
            rename_to = Some(unquote(p));
        } else if let Some(p) = line.strip_prefix("--- ") {
            old = strip_side(p);
        } else if let Some(p) = line.strip_prefix("+++ ") {
            new = strip_side(p);
        }
    }
    let (change_path, old_path) = if let (Some(from), Some(to)) = (&rename_from, &rename_to) {
        kind = ChangeKind::Renamed;
        (to.clone(), Some(from.clone()))
    } else {
        let path = match kind {
            ChangeKind::Deleted => old.clone().or(new.clone()),
            _ => new.clone().or(old.clone()),
        }
        .or_else(|| first.clone().map(|(_, b)| b))?;
        if old.is_none() && new.is_some() && kind == ChangeKind::Modified {
            kind = ChangeKind::Added;
        }
        if new.is_none() && old.is_some() && kind == ChangeKind::Modified {
            kind = ChangeKind::Deleted;
        }
        (path, None)
    };
    let (diff, added, removed) = if section.len() > MAX_DIFF_BYTES * 2 {
        (FileDiff::TooLarge(section.len()), 0, 0)
    } else {
        let parsed = patch::parse(section.as_bytes());
        match parsed.body {
            PatchBody::Binary => (FileDiff::Binary, 0, 0),
            PatchBody::TooLarge(n) => (FileDiff::TooLarge(n), 0, 0),
            PatchBody::Text(hunks) => {
                let lines: Vec<_> = hunks.into_iter().flat_map(|h| h.lines).collect();
                let added = lines.iter().filter(|l| l.kind == LineKind::Added).count();
                let removed = lines.iter().filter(|l| l.kind == LineKind::Removed).count();
                (FileDiff::Text(rumbo_diff::enrich(&lines)), added, removed)
            }
        }
    };
    Some(PrFile {
        change: FileChange {
            path: change_path,
            old_path,
            kind,
        },
        diff,
        added,
        removed,
    })
}

/// `a/x b/x` -> (`x`, `x`).
fn split_git_header(rest: &str) -> Option<(String, String)> {
    let rest = rest.trim();
    if let Some(r) = rest.strip_prefix("a/") {
        // The paths are equal unless renamed; try the middle first.
        let half = r.len().saturating_sub(3) / 2;
        if let Some(b) = r.get(half..).and_then(|s| s.strip_prefix(" b/"))
            && r.get(..half) == Some(b)
        {
            return Some((b.to_string(), b.to_string()));
        }
        if let Some(i) = r.find(" b/") {
            return Some((r[..i].to_string(), r[i + 3..].to_string()));
        }
    }
    None
}
