//! Comparing two branches and the history of one file.

use std::path::Path;

use gix::ObjectId;
use gix::bstr::ByteSlice as _;

use crate::read::{blob_at, diff_bytes, fail, open, open_cached, tree_changes};
use crate::write::run;
use crate::{ChangeKind, Commit, Error, FileChange, FileDiff};

/// Commits listed at most on each side of a comparison.
pub const MAX_COMPARE_COMMITS: usize = 1_000;
/// Commits listed at most in a file's history.
pub const MAX_FILE_COMMITS: usize = 2_000;

/// How two branches differ.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Comparison {
    /// Full ids the two names pointed to.
    pub a_id: String,
    pub b_id: String,
    /// Commits only `a` has, newest first.
    pub only_a: Vec<Commit>,
    /// Commits only `b` has, newest first.
    pub only_b: Vec<Commit>,
    /// Whether a list was cut at [`MAX_COMPARE_COMMITS`].
    pub truncated: bool,
    /// Files that differ from `a`'s last commit to `b`'s.
    pub files: Vec<FileChange>,
}

fn resolve(repo: &gix::Repository, name: &str) -> Result<ObjectId, Error> {
    let id = repo
        .rev_parse_single(name)
        .map_err(fail)?
        .object()
        .map_err(fail)?
        .peel_to_commit()
        .map_err(fail)?
        .id;
    Ok(id)
}

fn commit_info(repo: &gix::Repository, id: ObjectId) -> Result<Commit, Error> {
    let commit = repo.find_commit(id).map_err(fail)?;
    let decoded = commit.decode().map_err(fail)?;
    let author = decoded.author().map_err(fail)?;
    Ok(Commit {
        id: id.to_string(),
        parents: decoded.parents().map(|p| p.to_string()).collect(),
        subject: decoded
            .message
            .lines()
            .next()
            .unwrap_or_default()
            .to_str_lossy()
            .trim()
            .to_string(),
        author: author.name.trim().to_str_lossy().into_owned(),
        email: author.email.trim().to_str_lossy().into_owned(),
        time: decoded.committer().map_or(0, |c| c.seconds().max(0) as u64),
    })
}

/// Commits reachable from `tip` but not from `hide`, newest first.
fn only_in(
    repo: &gix::Repository,
    tip: ObjectId,
    hide: ObjectId,
) -> Result<(Vec<Commit>, bool), Error> {
    let walk = repo
        .rev_walk([tip])
        .with_hidden([hide])
        .sorting(gix::revision::walk::Sorting::ByCommitTime(
            Default::default(),
        ))
        .all()
        .map_err(fail)?;
    let mut out = Vec::new();
    for info in walk {
        let info = info.map_err(fail)?;
        if out.len() == MAX_COMPARE_COMMITS {
            return Ok((out, true));
        }
        out.push(commit_info(repo, info.id)?);
    }
    Ok((out, false))
}

/// Compares two branches (or any commit names): the commits each one has
/// that the other lacks, and the files that differ between their last
/// commits.
pub fn compare(path: &Path, a: &str, b: &str) -> Result<Comparison, Error> {
    let repo = open_cached(path)?;
    let (a_id, b_id) = (resolve(&repo, a)?, resolve(&repo, b)?);
    let (only_a, cut_a) = only_in(&repo, a_id, b_id)?;
    let (only_b, cut_b) = only_in(&repo, b_id, a_id)?;
    let tree_a = repo.find_commit(a_id).map_err(fail)?.tree().map_err(fail)?;
    let tree_b = repo.find_commit(b_id).map_err(fail)?.tree().map_err(fail)?;
    let files = tree_changes(&repo, Some(&tree_a), &tree_b)?;
    Ok(Comparison {
        a_id: a_id.to_string(),
        b_id: b_id.to_string(),
        only_a,
        only_b,
        truncated: cut_a || cut_b,
        files,
    })
}

/// Diff of one file from commit `a` to commit `b` (full ids).
pub fn between_file_diff(
    path: &Path,
    a: &str,
    b: &str,
    file: &FileChange,
) -> Result<FileDiff, Error> {
    let repo = open_cached(path)?;
    let tree = |id: &str| -> Result<gix::Tree<'_>, Error> {
        repo.find_commit(crate::read::parse_id(id)?)
            .map_err(fail)?
            .tree()
            .map_err(fail)
    };
    let (tree_a, tree_b) = (tree(a)?, tree(b)?);
    let old = blob_at(&tree_a, file.old_path.as_deref().unwrap_or(&file.path));
    let new = blob_at(&tree_b, &file.path);
    Ok(diff_bytes(
        old.as_deref().unwrap_or_default(),
        new.as_deref().unwrap_or_default(),
    ))
}

/// One commit in a file's history.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileCommit {
    pub commit: Commit,
    /// The file as that commit changed it (its path then, and the old path
    /// if it was renamed there): pass it to
    /// [`crate::read::commit_file_diff`].
    pub file: FileChange,
}

/// Commits that changed `file` (a path relative to the repository root),
/// newest first, following renames.
pub fn file_history(path: &Path, file: &str) -> Result<Vec<FileCommit>, Error> {
    // `git log --follow` follows renames; gix has no equivalent yet.
    let root = crate::read::root(&open(path)?);
    let max = format!("--max-count={MAX_FILE_COMMITS}");
    let text = run(
        &root,
        &[
            crate::write::LITERAL_PATHS,
            "log",
            "--follow",
            "-M",
            "--name-status",
            &max,
            "--format=%x1e%H%x1f%P%x1f%an%x1f%ct%x1f%s",
            "--",
            file,
        ],
    )?;
    Ok(parse_log(&text))
}

/// Parses the output of the `git log` in [`file_history`].
fn parse_log(text: &str) -> Vec<FileCommit> {
    let mut out = Vec::new();
    for record in text.split('\x1e').filter(|r| !r.trim().is_empty()) {
        let mut lines = record.lines();
        let Some(header) = lines.next() else {
            continue;
        };
        let fields: Vec<&str> = header.split('\x1f').collect();
        if fields.len() < 5 {
            continue;
        }
        let Some(status) = lines.find(|l| l.contains('\t')) else {
            continue;
        };
        let cols: Vec<&str> = status.split('\t').collect();
        let code = cols[0].chars().next().unwrap_or('M');
        let (kind, old_path, path) = match (code, cols.len()) {
            ('R' | 'C', 3..) => (
                ChangeKind::Renamed,
                Some(cols[1].to_string()),
                cols[2].to_string(),
            ),
            ('A', _) => (ChangeKind::Added, None, cols[1].to_string()),
            ('D', _) => (ChangeKind::Deleted, None, cols[1].to_string()),
            _ => (ChangeKind::Modified, None, cols[1].to_string()),
        };
        out.push(FileCommit {
            commit: Commit {
                id: fields[0].to_string(),
                parents: fields[1].split_whitespace().map(str::to_string).collect(),
                author: fields[2].to_string(),
                email: String::new(),
                time: fields[3].parse().unwrap_or(0),
                subject: fields[4..].join("\x1f"),
            },
            file: FileChange {
                path,
                old_path,
                kind,
            },
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_repo::TempRepo;

    #[test]
    fn compares_two_branches() {
        let repo = TempRepo::new("compare");
        repo.write("a.txt", "one\n");
        repo.write("same.txt", "same\n");
        repo.commit("first");
        repo.git(&["switch", "--quiet", "-c", "topic"]);
        repo.write("a.txt", "topic\n");
        repo.write("t.txt", "new on topic\n");
        repo.commit("topic 1");
        repo.write("t.txt", "new on topic, again\n");
        repo.commit("topic 2");
        repo.git(&["switch", "--quiet", "main"]);
        repo.write("m.txt", "main only\n");
        repo.commit("main 1");

        let cmp = compare(&repo.0, "main", "topic").unwrap();
        let subjects = |c: &[Commit]| c.iter().map(|c| c.subject.clone()).collect::<Vec<_>>();
        assert_eq!(subjects(&cmp.only_a), ["main 1"]);
        assert_eq!(subjects(&cmp.only_b), ["topic 2", "topic 1"]);
        assert!(!cmp.truncated);
        let files: Vec<(&str, ChangeKind)> = cmp
            .files
            .iter()
            .map(|f| (f.path.as_str(), f.kind))
            .collect();
        assert_eq!(
            files,
            [
                ("a.txt", ChangeKind::Modified),
                ("m.txt", ChangeKind::Deleted),
                ("t.txt", ChangeKind::Added),
            ]
        );
        match between_file_diff(&repo.0, &cmp.a_id, &cmp.b_id, &cmp.files[0]).unwrap() {
            FileDiff::Text(lines) => assert_eq!(rumbo_diff::stats(&lines), (1, 1)),
            other => panic!("{other:?}"),
        }

        let same = compare(&repo.0, "main", "main").unwrap();
        assert!(same.only_a.is_empty() && same.only_b.is_empty() && same.files.is_empty());
        assert!(compare(&repo.0, "main", "nope").is_err());
    }

    #[test]
    fn file_history_follows_renames() {
        let repo = TempRepo::new("file-history");
        let text = "line one\nline two\nline three\nline four\nline five\n";
        repo.write("old.txt", text);
        repo.write("other.txt", "x\n");
        repo.commit_at("add old", 1_000);
        repo.write("old.txt", &format!("{text}line six\n"));
        repo.commit_at("change old", 2_000);
        repo.git(&["mv", "old.txt", "new.txt"]);
        repo.commit_at("rename", 3_000);
        repo.write("other.txt", "y\n");
        repo.commit_at("unrelated", 4_000);
        repo.write("new.txt", &format!("{text}line six\nline seven\n"));
        repo.commit_at("change new", 5_000);

        let history = file_history(&repo.0, "new.txt").unwrap();
        let summary: Vec<(&str, &str, Option<&str>)> = history
            .iter()
            .map(|h| {
                (
                    h.commit.subject.as_str(),
                    h.file.path.as_str(),
                    h.file.old_path.as_deref(),
                )
            })
            .collect();
        assert_eq!(
            summary,
            [
                ("change new", "new.txt", None),
                ("rename", "new.txt", Some("old.txt")),
                ("change old", "old.txt", None),
                ("add old", "old.txt", None),
            ]
        );
        assert_eq!(history[3].file.kind, ChangeKind::Added);
        assert_eq!(history[0].commit.time, 5_000);

        // The diff at the rename commit compares the old path's content.
        let at_rename =
            crate::read::commit_file_diff(&repo.0, &history[1].commit.id, &history[1].file)
                .unwrap();
        match at_rename {
            FileDiff::Text(lines) => assert_eq!(rumbo_diff::stats(&lines), (0, 0)),
            other => panic!("{other:?}"),
        }
    }
}
