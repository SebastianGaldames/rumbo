//! Labels of the branch column: which branch and tag names a commit row
//! shows, and in which order.
//!
//! - A local branch and its copies on remotes that point at the same commit
//!   share one label (shown with both the "local" and the "remote" marks).
//!   If they point at different commits, each sits on its own row.
//! - Order: the current branch, then local branches, then branches that only
//!   exist on a remote, then tags. Within a group the base branch comes
//!   first, then names in order.
//! - The row shows the first label; the rest go behind a "+N".

use rumbo_core::{Ref, RefKind};

/// What a label stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LabelKind {
    Branch,
    Tag,
}

/// One label of the branch column.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefLabel {
    /// Name to show: the branch name without the remote (`main`), or the tag.
    pub name: String,
    pub kind: LabelKind,
    /// The local branch, as an index into the snapshot's refs.
    pub local: Option<u32>,
    /// Remote copies at this same commit (indices into the refs), with the
    /// remote's name: `("origin", 7)`.
    pub remotes: Vec<(String, u32)>,
    /// The tag, as an index into the refs.
    pub tag: Option<u32>,
    /// The checked out branch.
    pub current: bool,
}

impl RefLabel {
    /// The ref operations should use: the local branch if there is one, else
    /// the first remote copy, else the tag.
    pub fn main_ref(&self) -> u32 {
        self.local
            .or_else(|| self.remotes.first().map(|(_, i)| *i))
            .or(self.tag)
            .unwrap_or_default()
    }

    /// Whether the branch exists locally.
    pub fn is_local(&self) -> bool {
        self.local.is_some()
    }

    /// Whether the branch exists on a remote (at this commit).
    pub fn is_remote(&self) -> bool {
        !self.remotes.is_empty()
    }

    fn group(&self) -> u8 {
        match (self.kind, self.current, self.local.is_some()) {
            (LabelKind::Tag, _, _) => 3,
            (_, true, _) => 0,
            (_, _, true) => 1,
            _ => 2,
        }
    }
}

/// Splits a remote branch name into remote and branch, using the known
/// remote names (a remote's name may hold a `/`). Without a match, the part
/// before the first `/` is the remote.
pub fn split_remote<'a>(name: &'a str, remotes: &[String]) -> (&'a str, &'a str) {
    let known = remotes
        .iter()
        .filter(|r| {
            name.len() > r.len() + 1
                && name.starts_with(r.as_str())
                && name.as_bytes()[r.len()] == b'/'
        })
        .max_by_key(|r| r.len());
    match known {
        Some(r) => (&name[..r.len()], &name[r.len() + 1..]),
        None => name.split_once('/').unwrap_or(("", name)),
    }
}

/// The labels of one commit, main one first.
///
/// - `refs`: every ref of the snapshot; `at`: the indices pointing here.
/// - `current`: the checked out branch; `base`: `main` or the like.
/// - `remotes`: the repository's remote names (to split `origin/x`).
pub fn labels_at(
    refs: &[Ref],
    at: &[u32],
    current: Option<&str>,
    base: Option<&str>,
    remotes: &[String],
) -> Vec<RefLabel> {
    let mut labels: Vec<RefLabel> = Vec::new();
    let find = |labels: &mut Vec<RefLabel>, name: &str| -> usize {
        match labels
            .iter()
            .position(|l| l.kind == LabelKind::Branch && l.name == name)
        {
            Some(i) => i,
            None => {
                labels.push(RefLabel {
                    name: name.to_string(),
                    kind: LabelKind::Branch,
                    local: None,
                    remotes: Vec::new(),
                    tag: None,
                    current: false,
                });
                labels.len() - 1
            }
        }
    };
    for &i in at {
        let Some(r) = refs.get(i as usize) else {
            continue;
        };
        match r.kind {
            RefKind::Local => {
                let l = find(&mut labels, &r.name);
                labels[l].local = Some(i);
                labels[l].current = current == Some(r.name.as_str());
            }
            RefKind::Remote => {
                let (remote, branch) = split_remote(&r.name, remotes);
                let l = find(&mut labels, branch);
                labels[l].remotes.push((remote.to_string(), i));
            }
            RefKind::Tag => labels.push(RefLabel {
                name: r.name.clone(),
                kind: LabelKind::Tag,
                local: None,
                remotes: Vec::new(),
                tag: Some(i),
                current: false,
            }),
        }
    }
    for l in &mut labels {
        // `origin` first among the remotes.
        l.remotes
            .sort_by(|a, b| (a.0 != "origin", &a.0).cmp(&(b.0 != "origin", &b.0)));
    }
    labels.sort_by(|a, b| {
        let key = |l: &RefLabel| {
            (
                l.group(),
                !(l.kind == LabelKind::Branch && Some(l.name.as_str()) == base),
                l.name.clone(),
            )
        };
        key(a).cmp(&key(b))
    });
    labels
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(name: &str, kind: RefKind) -> Ref {
        Ref {
            name: name.into(),
            kind,
            target: "c1".into(),
        }
    }

    fn all(refs: &[Ref]) -> Vec<u32> {
        (0..refs.len() as u32).collect()
    }

    fn origin() -> Vec<String> {
        vec!["origin".into()]
    }

    #[test]
    fn local_and_remote_at_the_same_commit_share_a_label() {
        let refs = [
            r("origin/feature", RefKind::Remote),
            r("feature", RefKind::Local),
        ];
        let labels = labels_at(&refs, &all(&refs), None, None, &origin());
        assert_eq!(labels.len(), 1);
        assert_eq!(labels[0].name, "feature");
        assert_eq!(labels[0].local, Some(1));
        assert_eq!(labels[0].remotes, vec![("origin".to_string(), 0)]);
        assert!(labels[0].is_local() && labels[0].is_remote());
        assert_eq!(labels[0].main_ref(), 1);
    }

    #[test]
    fn a_remote_alone_keeps_its_own_label() {
        // The local `feature` is elsewhere: only the remote copy is here.
        let refs = [r("origin/feature", RefKind::Remote)];
        let labels = labels_at(&refs, &all(&refs), None, None, &origin());
        assert_eq!(labels.len(), 1);
        assert!(!labels[0].is_local());
        assert!(labels[0].is_remote());
        assert_eq!(labels[0].main_ref(), 0);
    }

    #[test]
    fn current_branch_comes_first_then_local_remote_and_tags() {
        let refs = [
            r("v1.0", RefKind::Tag),
            r("origin/zeta", RefKind::Remote),
            r("alpha", RefKind::Local),
            r("work", RefKind::Local),
            r("main", RefKind::Local),
        ];
        let labels = labels_at(&refs, &all(&refs), Some("work"), Some("main"), &origin());
        let names: Vec<&str> = labels.iter().map(|l| l.name.as_str()).collect();
        assert_eq!(names, ["work", "main", "alpha", "zeta", "v1.0"]);
        assert!(labels[0].current);
        assert_eq!(labels[4].kind, LabelKind::Tag);
        // One shown, the rest behind "+4".
        assert_eq!(labels.len() - 1, 4);
    }

    #[test]
    fn without_a_current_branch_here_local_wins_over_remote() {
        let refs = [r("origin/main", RefKind::Remote), r("dev", RefKind::Local)];
        let labels = labels_at(&refs, &all(&refs), Some("other"), Some("main"), &origin());
        assert_eq!(labels[0].name, "dev");
        assert_eq!(labels[1].name, "main");
    }

    #[test]
    fn several_remotes_share_the_label_origin_first() {
        let refs = [
            r("upstream/main", RefKind::Remote),
            r("origin/main", RefKind::Remote),
            r("main", RefKind::Local),
        ];
        let remotes = vec!["upstream".to_string(), "origin".to_string()];
        let labels = labels_at(&refs, &all(&refs), Some("main"), Some("main"), &remotes);
        assert_eq!(labels.len(), 1);
        let names: Vec<&str> = labels[0].remotes.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, ["origin", "upstream"]);
    }

    #[test]
    fn remote_names_with_slashes() {
        let remotes = vec!["team/fork".to_string(), "team".to_string()];
        assert_eq!(
            split_remote("team/fork/x/y", &remotes),
            ("team/fork", "x/y")
        );
        assert_eq!(split_remote("team/x", &remotes), ("team", "x"));
        assert_eq!(split_remote("origin/a/b", &[]), ("origin", "a/b"));
    }

    #[test]
    fn a_tag_named_like_a_branch_stays_apart() {
        let refs = [r("release", RefKind::Tag), r("release", RefKind::Local)];
        let labels = labels_at(&refs, &all(&refs), None, None, &origin());
        assert_eq!(labels.len(), 2);
        assert_eq!(labels[0].kind, LabelKind::Branch);
        assert_eq!(labels[1].kind, LabelKind::Tag);
    }
}
