//! Stashes: uncommitted changes put aside to get back later.

use std::path::Path;

use crate::Error;
use crate::merge::Outcome;
use crate::sync::conflicted_files;
use crate::write::{Run, run, run_en, spawn};

/// One saved stash.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stash {
    /// Position in the list: `stash@{index}`.
    pub index: usize,
    /// Id of the stash commit (its diff against its first parent is what
    /// was saved, apart from new files).
    pub id: String,
    /// The message: the one given, or git's "WIP on <branch>: ...".
    pub message: String,
    /// The branch it was saved on, when git's message says it.
    pub branch: Option<String>,
    pub time: u64,
}

impl Stash {
    pub fn name(&self) -> String {
        format!("stash@{{{}}}", self.index)
    }
}

/// Splits git's stash subject (`On main: message`, `WIP on main: abc
/// subject`) into branch and message.
fn split_subject(subject: &str) -> (Option<String>, String) {
    for prefix in ["WIP on ", "On "] {
        if let Some(rest) = subject.strip_prefix(prefix)
            && let Some((branch, message)) = rest.split_once(": ")
        {
            return (Some(branch.to_string()), message.to_string());
        }
    }
    (None, subject.to_string())
}

/// The saved stashes, newest first.
pub fn list(repo: &Path) -> Result<Vec<Stash>, Error> {
    // Most repositories have none: not worth running `git` for it.
    if matches!(crate::read::has_stash(repo), Ok(false)) {
        return Ok(Vec::new());
    }
    let text = run(repo, &["stash", "list", "--format=%H%x1f%ct%x1f%gs"])?;
    Ok(text
        .lines()
        .filter(|l| !l.is_empty())
        .enumerate()
        .filter_map(|(index, line)| {
            let mut parts = line.splitn(3, '\x1f');
            let id = parts.next()?.to_string();
            let time = parts.next()?.parse().unwrap_or(0);
            let (branch, message) = split_subject(parts.next().unwrap_or_default());
            Some(Stash {
                index,
                id,
                message,
                branch,
                time,
            })
        })
        .collect())
}

/// Where the stash with `id` is in the list now. The list may have changed
/// since it was read (another program saved a stash), and its old position
/// would be another one's.
pub fn index_of(repo: &Path, id: &str) -> Result<usize, Error> {
    list(repo)?
        .iter()
        .find(|s| s.id == id)
        .map(|s| s.index)
        .ok_or_else(|| Error::Git("error: that stash is not there any more".into()))
}

/// Puts the uncommitted changes aside. Returns `false` when there was
/// nothing to save.
pub fn save(repo: &Path, message: Option<&str>, include_untracked: bool) -> Result<bool, Error> {
    let mut args = vec!["stash", "push"];
    if include_untracked {
        args.push("--include-untracked");
    }
    let message = message.map(str::trim).filter(|m| !m.is_empty());
    if let Some(m) = message {
        args.extend(["--message", m]);
    }
    let out = run_en(repo, &args)?;
    Ok(!out.contains("No local changes to save"))
}

/// Brings a stash's changes back into the working folder. With `pop`, the
/// stash is deleted afterwards, unless there were conflicts (git keeps it
/// then).
pub fn apply(repo: &Path, index: usize, pop: bool) -> Result<Outcome, Error> {
    let name = format!("stash@{{{index}}}");
    let verb = if pop { "pop" } else { "apply" };
    let output = spawn(
        repo,
        &["stash", verb, &name],
        Run {
            english: true,
            ..Run::default()
        },
    )?;
    if output.success {
        return Ok(Outcome::Done);
    }
    let conflicts = conflicted_files(repo).len();
    if conflicts > 0 {
        return Ok(Outcome::Conflicts(conflicts));
    }
    Err(Error::Git(output.combined()))
}

/// Deletes a stash. Cannot be undone.
pub fn drop(repo: &Path, index: usize) -> Result<(), Error> {
    run_en(repo, &["stash", "drop", &format!("stash@{{{index}}}")]).map(|_| ())
}

/// What a stash saved: like [`crate::read::commit_detail`] of the stash
/// commit, plus the new files it put aside (git keeps those in a third
/// parent).
pub fn detail(repo: &Path, id: &str) -> Result<crate::CommitDetail, Error> {
    let mut detail = crate::read::commit_detail(repo, id)?;
    if let Some(untracked) = detail.parents.get(2).cloned() {
        let added = crate::read::commit_detail(repo, &untracked)?.files;
        for file in added {
            if !detail.files.iter().any(|f| f.path == file.path) {
                detail.files.push(file);
            }
        }
        detail.files.sort_by(|a, b| a.path.cmp(&b.path));
    }
    Ok(detail)
}

/// Diff of one file of a stash (see [`detail`]).
pub fn file_diff(
    repo: &Path,
    id: &str,
    file: &crate::FileChange,
) -> Result<crate::FileDiff, Error> {
    let detail = crate::read::commit_detail(repo, id)?;
    if detail.files.iter().any(|f| f.path == file.path) {
        return crate::read::commit_file_diff(repo, id, file);
    }
    match detail.parents.get(2) {
        Some(untracked) => crate::read::commit_file_diff(repo, untracked, file),
        None => crate::read::commit_file_diff(repo, id, file),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_repo::TempRepo;

    #[test]
    fn save_list_apply_pop_and_drop() {
        let repo = TempRepo::new("stash");
        repo.write("a.txt", "one\n");
        repo.commit("first");
        assert!(!save(&repo.0, None, false).unwrap());

        repo.write("a.txt", "changed\n");
        repo.write("new.txt", "new\n");
        assert!(save(&repo.0, Some("half done"), true).unwrap());
        assert_eq!(repo.read("a.txt"), "one\n");
        assert!(!repo.0.join("new.txt").exists());

        repo.write("a.txt", "other\n");
        assert!(save(&repo.0, None, false).unwrap());

        let stashes = list(&repo.0).unwrap();
        assert_eq!(stashes.len(), 2);
        assert_eq!(stashes[1].message, "half done");
        assert_eq!(stashes[1].branch.as_deref(), Some("main"));
        assert_eq!(stashes[0].index, 0);
        assert!(stashes[0].message.contains("first"));
        assert_eq!(stashes[1].name(), "stash@{1}");

        // The stash's diff is what was saved, new files included.
        let saved = detail(&repo.0, &stashes[1].id).unwrap();
        let paths: Vec<&str> = saved.files.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(paths, ["a.txt", "new.txt"]);
        match file_diff(&repo.0, &stashes[1].id, &saved.files[1]).unwrap() {
            crate::FileDiff::Text(lines) => assert_eq!(rumbo_diff::stats(&lines), (1, 0)),
            other => panic!("{other:?}"),
        }

        assert_eq!(apply(&repo.0, 1, false).unwrap(), Outcome::Done);
        assert_eq!(repo.read("a.txt"), "changed\n");
        assert_eq!(repo.read("new.txt"), "new\n");
        assert_eq!(list(&repo.0).unwrap().len(), 2);

        repo.git(&["checkout", "--", "a.txt"]);
        std::fs::remove_file(repo.0.join("new.txt")).unwrap();
        assert_eq!(apply(&repo.0, 1, true).unwrap(), Outcome::Done);
        assert_eq!(list(&repo.0).unwrap().len(), 1);

        drop(&repo.0, 0).unwrap();
        assert!(list(&repo.0).unwrap().is_empty());
    }

    #[test]
    fn applying_a_stash_can_conflict() {
        let repo = TempRepo::new("stash-conflict");
        repo.write("a.txt", "one\n");
        repo.commit("first");
        repo.write("a.txt", "stashed\n");
        assert!(save(&repo.0, None, false).unwrap());
        repo.write("a.txt", "committed meanwhile\n");
        repo.commit("second");

        assert_eq!(apply(&repo.0, 0, true).unwrap(), Outcome::Conflicts(1));
        // git keeps the stash when popping stops with conflicts.
        assert_eq!(list(&repo.0).unwrap().len(), 1);
        assert!(crate::merge::in_progress(&repo.0.join(".git")).is_none());
        let file = crate::conflict::ConflictFile::parse(&repo.read("a.txt"));
        assert_eq!(file.blocks(), 1);
        let block = file.block_list().next().unwrap();
        assert_eq!(block.ours, "committed meanwhile\n");
        assert_eq!(block.theirs, "stashed\n");

        // Cancelling puts the file back as committed; the stash stays.
        crate::merge::abort_operation(&repo.0, &repo.0.join(".git")).unwrap();
        assert_eq!(repo.read("a.txt"), "committed meanwhile\n");
        assert!(crate::sync::conflicted_files(&repo.0).is_empty());
    }

    #[test]
    fn a_stash_is_found_after_others_are_saved() {
        let repo = TempRepo::new("stash-index");
        repo.write("a.txt", "one\n");
        repo.commit("first");
        repo.write("a.txt", "two\n");
        save(&repo.0, Some("older"), false).unwrap();
        let older = list(&repo.0).unwrap().remove(0);
        repo.write("a.txt", "three\n");
        save(&repo.0, Some("newer"), false).unwrap();
        assert_eq!(index_of(&repo.0, &older.id).unwrap(), 1);
        super::drop(&repo.0, 1).unwrap();
        assert!(index_of(&repo.0, &older.id).is_err());
    }
}
