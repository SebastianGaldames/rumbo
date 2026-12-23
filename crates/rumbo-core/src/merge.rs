//! Merge, rebase (simple, not interactive), and finishing or cancelling an
//! operation that stopped with conflicts.

use std::path::Path;

use crate::Error;
use crate::sync::conflicted_files;
use crate::write::{Run, check, run, run_paths, spawn};

/// How an operation ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// Nothing to do: the branch already had everything.
    UpToDate,
    Done,
    /// Stopped with conflicts in this many files.
    Conflicts(usize),
}

/// An operation git started and has not finished.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operation {
    Merge,
    Rebase,
    CherryPick,
    Revert,
}

/// An operation in progress and what it is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InProgress {
    pub operation: Operation,
    /// What is being brought in (merge: the other branch) or, for a rebase,
    /// the branch being moved.
    pub subject: Option<String>,
    /// Rebase: which commit of how many is being replayed.
    pub step: Option<(usize, usize)>,
    /// The merged branch came from a remote (a pull).
    pub from_remote: bool,
}

fn read_trim(path: &Path) -> Option<String> {
    std::fs::read_to_string(path)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

/// The text between the first pair of single quotes: `Merge branch 'x'`.
fn quoted(text: &str) -> Option<String> {
    let start = text.find('\'')? + 1;
    let end = start + text[start..].find('\'')?;
    Some(text[start..end].to_string())
}

/// Reads which operation is in progress from the repository's Git folder,
/// without starting git.
pub fn in_progress(git_dir: &Path) -> Option<InProgress> {
    for dir in ["rebase-merge", "rebase-apply"] {
        let d = git_dir.join(dir);
        if d.is_dir() {
            // `rebase-apply` is also used by `git am`.
            if dir == "rebase-apply" && d.join("applying").exists() {
                continue;
            }
            let subject = read_trim(&d.join("head-name"))
                .map(|h| h.trim_start_matches("refs/heads/").to_string());
            let (step, total) = if dir == "rebase-merge" {
                ("msgnum", "end")
            } else {
                ("next", "last")
            };
            let step = read_trim(&d.join(step))
                .and_then(|s| s.parse().ok())
                .zip(read_trim(&d.join(total)).and_then(|s| s.parse().ok()));
            return Some(InProgress {
                operation: Operation::Rebase,
                subject,
                step,
                from_remote: false,
            });
        }
    }
    let simple = |operation, subject| {
        Some(InProgress {
            operation,
            subject,
            step: None,
            from_remote: false,
        })
    };
    if git_dir.join("MERGE_HEAD").exists() {
        // "Merge branch 'x'", or after a pull "Merge branch 'x' of <url>".
        let first = read_trim(&git_dir.join("MERGE_MSG"))
            .and_then(|m| m.lines().next().map(str::to_string))
            .unwrap_or_default();
        return Some(InProgress {
            operation: Operation::Merge,
            subject: quoted(&first),
            step: None,
            from_remote: first.contains("' of "),
        });
    }
    if git_dir.join("CHERRY_PICK_HEAD").exists() {
        return simple(Operation::CherryPick, None);
    }
    if git_dir.join("REVERT_HEAD").exists() {
        return simple(Operation::Revert, None);
    }
    None
}

fn head(repo: &Path) -> Option<String> {
    run(repo, &["rev-parse", "--verify", "--quiet", "HEAD"])
        .ok()
        .map(|s| s.trim().to_string())
}

fn no_editor() -> Run<'static> {
    Run {
        english: true,
        no_editor: true,
        ..Run::default()
    }
}

/// Runs an operation that may stop with conflicts.
fn integrate(repo: &Path, args: &[&str]) -> Result<Outcome, Error> {
    let before = head(repo);
    let output = spawn(repo, args, no_editor())?;
    if !output.success {
        let conflicts = conflicted_files(repo).len();
        if conflicts > 0 {
            return Ok(Outcome::Conflicts(conflicts));
        }
        return Err(Error::Git(output.combined()));
    }
    Ok(if head(repo) == before {
        Outcome::UpToDate
    } else {
        Outcome::Done
    })
}

/// Brings `branch` into the current branch (`git merge`). Fast-forwards
/// when possible; otherwise makes a merge commit with git's message.
pub fn merge(repo: &Path, branch: &str) -> Result<Outcome, Error> {
    integrate(repo, &["merge", "--no-edit", branch])
}

/// Moves the current branch's own commits on top of `onto` (`git rebase`).
pub fn rebase(repo: &Path, onto: &str) -> Result<Outcome, Error> {
    integrate(repo, &["rebase", onto])
}

/// Finishes the operation in progress once every conflict is resolved: the
/// merge commit, or the next steps of a rebase (which may stop again).
/// With no operation (conflicts from applying a stash), there is nothing
/// left to do.
pub fn continue_operation(repo: &Path, git_dir: &Path) -> Result<Outcome, Error> {
    let Some(state) = in_progress(git_dir) else {
        return Ok(Outcome::Done);
    };
    let args: &[&str] = match state.operation {
        Operation::Merge => {
            if !conflicted_files(repo).is_empty() {
                return Err(Error::Git(
                    "error: you need to resolve your current index first".into(),
                ));
            }
            // Without `--no-edit`, which would leave git's "# Conflicts:"
            // notes in the message (no editor opens: see `no_editor`).
            &["commit"]
        }
        Operation::Rebase => &["rebase", "--continue"],
        Operation::CherryPick => &["cherry-pick", "--continue"],
        Operation::Revert => &["revert", "--continue"],
    };
    let output = spawn(repo, args, no_editor())?;
    if output.success {
        return Ok(Outcome::Done);
    }
    let conflicts = conflicted_files(repo).len();
    if conflicts > 0 {
        return Ok(Outcome::Conflicts(conflicts));
    }
    Err(Error::Git(output.combined()))
}

/// Cancels the operation in progress and goes back to how things were
/// before it started. With no operation (conflicts from applying a stash),
/// the files the stash touched go back to the last commit; the stash is
/// kept, and so is what was already staged in other files.
pub fn abort_operation(repo: &Path, git_dir: &Path) -> Result<(), Error> {
    let args: &[&str] = match in_progress(git_dir).map(|s| s.operation) {
        Some(Operation::Merge) => &["merge", "--abort"],
        Some(Operation::Rebase) => &["rebase", "--abort"],
        Some(Operation::CherryPick) => &["cherry-pick", "--abort"],
        Some(Operation::Revert) => &["revert", "--abort"],
        None => return undo_stash(repo),
    };
    check(spawn(repo, args, no_editor())?).map(drop)
}

/// Puts back to the last commit the files of a stash that was applied with
/// conflicts. (`git reset --merge` would also throw away what the person
/// had staged in files the stash never touched.)
fn undo_stash(repo: &Path) -> Result<(), Error> {
    let names = |args: &[&str]| -> Result<Vec<String>, Error> {
        let mut all = vec!["diff", "--name-only", "--no-renames", "-z"];
        all.extend_from_slice(args);
        Ok(run(repo, &all)?
            .split('\0')
            .filter(|p| !p.is_empty())
            .map(str::to_string)
            .collect())
    };
    let conflicted = conflicted_files(repo);
    let mut undo = conflicted.clone();
    for stash in crate::stash::list(repo)? {
        let touched = names(&[&format!("{}^1", stash.id), &stash.id])?;
        // The stash that was applied: git does not say which one it was.
        if !conflicted.iter().all(|c| touched.contains(c)) {
            continue;
        }
        // Files edited again since then keep their edits.
        let edited = names(&[])?;
        undo.extend(
            names(&["--cached", "HEAD"])?
                .into_iter()
                .filter(|p| touched.contains(p) && !edited.contains(p) && !conflicted.contains(p)),
        );
        break;
    }
    let paths: Vec<&str> = undo.iter().map(String::as_str).collect();
    run_paths(
        repo,
        &[
            "restore",
            "--quiet",
            "--source=HEAD",
            "--staged",
            "--worktree",
        ],
        &paths,
    )
}

/// Marks a file as resolved (`git add`).
pub fn mark_resolved(repo: &Path, path: &str) -> Result<(), Error> {
    run_paths(repo, &["add"], &[path])
}

/// A whole side of a conflicted file, in git's terms.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// The branch that was checked out (during a rebase: the branch being
    /// rebased onto).
    Ours,
    /// What was being brought in (during a rebase: the person's commit).
    Theirs,
}

/// Resolves a file by keeping one side's whole version, and marks it
/// resolved. If that side deleted the file, the file is deleted.
pub fn take_side(repo: &Path, path: &str, side: Side) -> Result<(), Error> {
    let flag = match side {
        Side::Ours => "--ours",
        Side::Theirs => "--theirs",
    };
    match run_paths(repo, &["checkout", flag], &[path]) {
        Ok(_) => mark_resolved(repo, path),
        Err(Error::Git(text)) if text.contains("does not have") => {
            run_paths(repo, &["rm", "--quiet"], &[path])
        }
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::conflict::{Choice, ConflictFile};
    use crate::test_repo::TempRepo;

    /// main and `topic` both change the same line of a.txt.
    fn diverged(name: &str) -> TempRepo {
        let repo = TempRepo::new(name);
        repo.write("a.txt", "one\ntwo\nthree\n");
        repo.commit("first");
        repo.git(&["switch", "--quiet", "-c", "topic"]);
        repo.write("a.txt", "one\nTOPIC\nthree\n");
        repo.write("t.txt", "topic file\n");
        repo.commit("topic change");
        repo.git(&["switch", "--quiet", "main"]);
        repo.write("a.txt", "one\nMAIN\nthree\n");
        repo.commit("main change");
        repo
    }

    fn git_dir(repo: &TempRepo) -> std::path::PathBuf {
        repo.0.join(".git")
    }

    #[test]
    fn merge_fast_forward_and_up_to_date() {
        let repo = TempRepo::new("merge-ff");
        repo.write("a.txt", "a\n");
        repo.commit("first");
        repo.git(&["switch", "--quiet", "-c", "topic"]);
        repo.write("b.txt", "b\n");
        repo.commit("second");
        repo.git(&["switch", "--quiet", "main"]);
        assert_eq!(merge(&repo.0, "topic").unwrap(), Outcome::Done);
        assert_eq!(repo.read("b.txt"), "b\n");
        assert_eq!(merge(&repo.0, "topic").unwrap(), Outcome::UpToDate);
    }

    #[test]
    fn merge_with_conflicts_resolve_and_finish() {
        let repo = diverged("merge-conflict");
        assert_eq!(merge(&repo.0, "topic").unwrap(), Outcome::Conflicts(1));
        let state = in_progress(&git_dir(&repo)).unwrap();
        assert_eq!(state.operation, Operation::Merge);
        assert_eq!(state.subject.as_deref(), Some("topic"));

        // Finishing too early is refused.
        let err = continue_operation(&repo.0, &git_dir(&repo)).unwrap_err();
        assert_eq!(
            crate::problem::explain(&err.to_string()),
            crate::problem::Problem::Unmerged
        );

        let mut file = ConflictFile::parse(&repo.read("a.txt"));
        assert_eq!(file.pending(), 1);
        file.resolve(0, Choice::Both);
        repo.write("a.txt", &file.render());
        mark_resolved(&repo.0, "a.txt").unwrap();
        assert!(conflicted_files(&repo.0).is_empty());

        assert_eq!(
            continue_operation(&repo.0, &git_dir(&repo)).unwrap(),
            Outcome::Done
        );
        assert!(in_progress(&git_dir(&repo)).is_none());
        assert_eq!(repo.read("a.txt"), "one\nMAIN\nTOPIC\nthree\n");
        let parents = repo.git(&["log", "-1", "--format=%P"]);
        assert_eq!(parents.split_whitespace().count(), 2);
        let message = repo.git(&["log", "-1", "--format=%B"]);
        assert_eq!(message.trim(), "Merge branch 'topic'");
    }

    #[test]
    fn undoing_a_stash_keeps_what_was_staged() {
        let repo = TempRepo::new("stash-undo");
        for f in ["a.txt", "b.txt", "mine.txt"] {
            repo.write(f, "one\n");
        }
        repo.commit("first");
        repo.write("a.txt", "stashed\n");
        repo.write("b.txt", "stashed\n");
        repo.write("added.txt", "stashed\n");
        repo.git(&["add", "added.txt"]);
        crate::stash::save(&repo.0, None, false).unwrap();
        repo.write("a.txt", "other\n");
        repo.commit("second");
        repo.write("mine.txt", "my work\n");
        repo.git(&["add", "mine.txt"]);

        let out = crate::stash::apply(&repo.0, 0, true).unwrap();
        assert_eq!(out, Outcome::Conflicts(1));
        abort_operation(&repo.0, &git_dir(&repo)).unwrap();
        assert_eq!(repo.read("a.txt"), "other\n");
        assert_eq!(repo.read("b.txt"), "one\n");
        assert!(!repo.0.join("added.txt").exists());
        assert_eq!(repo.read("mine.txt"), "my work\n");
        assert_eq!(repo.staged("mine.txt"), "my work\n");
        assert_eq!(repo.git(&["status", "--short"]).trim(), "M  mine.txt");
        assert_eq!(crate::stash::list(&repo.0).unwrap().len(), 1);
    }

    #[test]
    fn merge_abort_goes_back() {
        let repo = diverged("merge-abort");
        let before = repo.git(&["rev-parse", "HEAD"]);
        assert_eq!(merge(&repo.0, "topic").unwrap(), Outcome::Conflicts(1));
        abort_operation(&repo.0, &git_dir(&repo)).unwrap();
        assert!(in_progress(&git_dir(&repo)).is_none());
        assert_eq!(repo.git(&["rev-parse", "HEAD"]), before);
        assert_eq!(repo.read("a.txt"), "one\nMAIN\nthree\n");
    }

    #[test]
    fn rebase_with_conflicts_resolve_and_continue() {
        let repo = diverged("rebase-conflict");
        repo.git(&["switch", "--quiet", "topic"]);
        assert_eq!(rebase(&repo.0, "main").unwrap(), Outcome::Conflicts(1));
        let state = in_progress(&git_dir(&repo)).unwrap();
        assert_eq!(state.operation, Operation::Rebase);
        assert_eq!(state.subject.as_deref(), Some("topic"));
        assert_eq!(state.step, Some((1, 1)));

        // During a rebase, "theirs" is the person's own commit.
        take_side(&repo.0, "a.txt", Side::Theirs).unwrap();
        assert_eq!(repo.read("a.txt"), "one\nTOPIC\nthree\n");
        assert_eq!(
            continue_operation(&repo.0, &git_dir(&repo)).unwrap(),
            Outcome::Done
        );
        assert!(in_progress(&git_dir(&repo)).is_none());
        assert_eq!(repo.current_branch(), "topic");
        let log = repo.git(&["log", "--format=%s"]);
        assert_eq!(
            log.lines().collect::<Vec<_>>(),
            ["topic change", "main change", "first"]
        );
    }

    #[test]
    fn rebase_up_to_date_and_abort() {
        let repo = diverged("rebase-abort");
        repo.git(&["switch", "--quiet", "topic"]);
        assert_eq!(rebase(&repo.0, "topic").unwrap(), Outcome::UpToDate);
        assert_eq!(rebase(&repo.0, "main").unwrap(), Outcome::Conflicts(1));
        abort_operation(&repo.0, &git_dir(&repo)).unwrap();
        assert!(in_progress(&git_dir(&repo)).is_none());
        assert_eq!(repo.read("a.txt"), "one\nTOPIC\nthree\n");
    }

    #[test]
    fn rebase_refuses_uncommitted_changes() {
        let repo = diverged("rebase-dirty");
        repo.git(&["switch", "--quiet", "topic"]);
        repo.write("a.txt", "dirty\n");
        let err = rebase(&repo.0, "main").unwrap_err();
        assert_eq!(
            crate::problem::explain(&err.to_string()),
            crate::problem::Problem::DirtyTree
        );
    }
}
