//! Rewriting the current branch's history: moving it to another commit
//! (reset) and joining its latest commits into one (squash). Both run the
//! installed `git`; neither pushes, and Rumbo never forces a push, so
//! commits already on a remote are pointed out before anything changes.

use std::path::Path;

use crate::Error;
use crate::write::{run, run_en};

/// What a reset keeps of the work in the commits it leaves out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResetMode {
    /// Their changes stay, staged (`--soft`).
    Soft,
    /// Their changes stay, not staged (`--mixed`).
    Mixed,
    /// Their changes and every uncommitted change are thrown away
    /// (`--hard`).
    Hard,
}

/// What moving the current branch to a commit would do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResetPlan {
    /// Commits of the branch that would be left out.
    pub dropped: usize,
    /// Of those, the ones already on a remote.
    pub published: usize,
    /// Commits the branch would gain (the commit is on another line).
    pub gained: usize,
}

fn count(repo: &Path, args: &[&str]) -> Result<usize, Error> {
    let mut all = vec!["rev-list", "--count"];
    all.extend_from_slice(args);
    Ok(run(repo, &all)?.trim().parse().unwrap_or(0))
}

/// Commits in `range` already on a remote.
fn published(repo: &Path, range: &str) -> Result<usize, Error> {
    let all = count(repo, &[range])?;
    let local = count(repo, &[range, "--not", "--remotes"])?;
    Ok(all.saturating_sub(local))
}

/// What resetting the current branch to `commit` would do.
pub fn reset_plan(repo: &Path, commit: &str) -> Result<ResetPlan, Error> {
    let left = format!("{commit}..HEAD");
    Ok(ResetPlan {
        dropped: count(repo, &[&left])?,
        published: published(repo, &left)?,
        gained: count(repo, &[&format!("HEAD..{commit}")])?,
    })
}

/// Moves the current branch (or a detached HEAD) to `commit`.
pub fn reset(repo: &Path, commit: &str, mode: ResetMode) -> Result<(), Error> {
    let flag = match mode {
        ResetMode::Soft => "--soft",
        ResetMode::Mixed => "--mixed",
        ResetMode::Hard => "--hard",
    };
    run_en(repo, &["reset", "--quiet", flag, commit, "--"]).map(drop)
}

/// Why commits cannot be joined.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SquashProblem {
    /// The commit is not in the current branch's history.
    NotOnBranch,
    /// It is the last commit: nothing to join it with.
    OnlyOne,
    /// It is the repository's first commit.
    First,
    /// A merge commit is among them.
    Merges,
    /// Something is staged, and would end up in the joined commit.
    Staged,
    Git(Error),
}

impl From<Error> for SquashProblem {
    fn from(e: Error) -> Self {
        SquashProblem::Git(e)
    }
}

/// The commits that would be joined, oldest first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SquashPlan {
    /// Full ids and messages.
    pub commits: Vec<(String, String)>,
    /// How many are already on a remote.
    pub published: usize,
}

impl SquashPlan {
    /// The messages one after another, oldest first, as a starting point
    /// for the joined commit's message.
    pub fn message(&self) -> String {
        self.commits
            .iter()
            .map(|(_, m)| m.trim())
            .filter(|m| !m.is_empty())
            .collect::<Vec<_>>()
            .join("\n\n")
    }
}

/// What joining the commits from `oldest` to `newest` (both included, in
/// a row on the current branch) into one would do, or why it cannot be
/// done. They can be anywhere in the branch: the ones after them are put
/// back on top unchanged.
pub fn squash_plan(repo: &Path, oldest: &str, newest: &str) -> Result<SquashPlan, SquashProblem> {
    // Joining may run a rebase, and cancels it if it fails: never on top of
    // one the person has half way.
    let git_dir = run(repo, &["rev-parse", "--absolute-git-dir"])?;
    if crate::merge::in_progress(Path::new(git_dir.trim())).is_some() {
        return Err(SquashProblem::Git(Error::Git(
            "error: you need to resolve your current index first".into(),
        )));
    }
    let on_branch = |c: &str| run(repo, &["merge-base", "--is-ancestor", c, "HEAD"]).is_ok();
    let in_order = run(repo, &["merge-base", "--is-ancestor", oldest, newest]).is_ok();
    if !on_branch(oldest) || !on_branch(newest) || !in_order {
        return Err(SquashProblem::NotOnBranch);
    }
    let parent = format!("{oldest}^");
    if run(repo, &["rev-parse", "--verify", "--quiet", &parent]).is_err() {
        return Err(SquashProblem::First);
    }
    // The commits after them are replayed, so the whole line up to the
    // current commit must be straight.
    if count(repo, &["--merges", &format!("{parent}..HEAD")])? > 0 {
        return Err(SquashProblem::Merges);
    }
    let range = format!("{parent}..{newest}");
    if count(repo, &[&range])? < 2 {
        return Err(SquashProblem::OnlyOne);
    }
    // Ending at the current commit, the new one is made with `git commit`
    // from what is staged: something staged already would end up in it.
    if is_head(repo, newest)? && run(repo, &["diff", "--cached", "--quiet"]).is_err() {
        return Err(SquashProblem::Staged);
    }
    let log = run(repo, &["log", "--reverse", "--format=%H%x00%B%x1e", &range])?;
    let commits = log
        .split('\u{1e}')
        .filter_map(|entry| {
            let (id, message) = entry.trim_start_matches('\n').split_once('\0')?;
            Some((id.to_string(), message.to_string()))
        })
        .collect();
    Ok(SquashPlan {
        commits,
        published: published(repo, &range)?,
    })
}

fn full_id(repo: &Path, rev: &str) -> Result<String, Error> {
    Ok(run(repo, &["rev-parse", "--verify", rev])?
        .trim()
        .to_string())
}

fn is_head(repo: &Path, commit: &str) -> Result<bool, Error> {
    Ok(full_id(repo, commit)? == full_id(repo, "HEAD")?)
}

/// Joins the commits from `oldest` to `newest` into one with `message`.
/// Ending at the current commit, it is made with `git commit` (hooks run)
/// and uncommitted changes stay as they are; a failed commit puts the
/// branch back. Further down, the joined commit gets the same files as
/// `newest` and the commits after it are put back on top with `git rebase`
/// (uncommitted changes are set aside and restored). Returns git's output.
pub fn squash(
    repo: &Path,
    oldest: &str,
    newest: &str,
    message: &str,
) -> Result<String, SquashProblem> {
    squash_plan(repo, oldest, newest)?;
    let before = full_id(repo, "HEAD")?;
    let parent = format!("{oldest}^");
    if is_head(repo, newest)? {
        reset(repo, &parent, ResetMode::Soft)?;
        return match crate::write::commit(repo, message, false) {
            Ok(out) => Ok(out),
            Err(e) => {
                let _ = reset(repo, &before, ResetMode::Soft);
                Err(SquashProblem::Git(e))
            }
        };
    }
    let tree = format!("{newest}^{{tree}}");
    let out = crate::write::spawn(
        repo,
        &["commit-tree", &tree, "-p", &parent, "-F", "-"],
        crate::write::Run {
            stdin: Some(message.as_bytes()),
            english: true,
            ..Default::default()
        },
    )?;
    let joined = crate::write::check(out)?.trim().to_string();
    // Same files as `newest`: the commits after it apply without conflicts.
    let replay = run_en(
        repo,
        &[
            "-c",
            "rebase.autoStash=true",
            "rebase",
            "--quiet",
            "--onto",
            &joined,
            newest,
        ],
    );
    match replay {
        Ok(out) => Ok(out),
        Err(e) => {
            let _ = run(repo, &["rebase", "--abort"]);
            let _ = reset(repo, &before, ResetMode::Soft);
            Err(SquashProblem::Git(e))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_repo::TempRepo;

    fn head(repo: &TempRepo) -> String {
        repo.git(&["rev-parse", "HEAD"]).trim().to_string()
    }

    fn line(repo: &TempRepo, n: usize) -> String {
        repo.git(&["rev-parse", &format!("HEAD~{n}")])
            .trim()
            .to_string()
    }

    #[test]
    fn reset_modes() {
        let repo = TempRepo::new("rewrite-reset");
        repo.write("a.txt", "1\n");
        repo.commit("one");
        repo.write("a.txt", "2\n");
        repo.commit("two");
        repo.write("a.txt", "3\n");
        repo.commit("three");
        let one = line(&repo, 2);

        let plan = reset_plan(&repo.0, &one).unwrap();
        assert_eq!(
            plan,
            ResetPlan {
                dropped: 2,
                published: 0,
                gained: 0
            }
        );

        reset(&repo.0, &one, ResetMode::Soft).unwrap();
        assert_eq!(head(&repo), one);
        // The changes are staged.
        assert!(
            repo.git(&["diff", "--cached", "--name-only"])
                .contains("a.txt")
        );
        assert_eq!(repo.read("a.txt"), "3\n");

        repo.commit("three again");
        reset(&repo.0, &one, ResetMode::Mixed).unwrap();
        assert!(
            repo.git(&["diff", "--cached", "--name-only"])
                .trim()
                .is_empty()
        );
        assert_eq!(repo.read("a.txt"), "3\n");

        reset(&repo.0, &one, ResetMode::Hard).unwrap();
        assert_eq!(repo.read("a.txt"), "1\n");
    }

    #[test]
    fn published_commits_are_counted() {
        let remote = TempRepo::bare("rewrite-remote");
        let repo = TempRepo::clone_of("rewrite-local", &remote);
        repo.write("a.txt", "1\n");
        repo.commit("one");
        repo.write("a.txt", "2\n");
        repo.commit("two");
        repo.git(&["push", "--quiet", "origin", "HEAD"]);
        repo.write("a.txt", "3\n");
        repo.commit("three");
        let one = line(&repo, 2);
        let plan = reset_plan(&repo.0, &one).unwrap();
        assert_eq!((plan.dropped, plan.published), (2, 1));
        let squash = squash_plan(&repo.0, &line(&repo, 1), &head(&repo)).unwrap();
        assert_eq!((squash.commits.len(), squash.published), (2, 1));
    }

    #[test]
    fn squash_joins_the_latest_commits() {
        let repo = TempRepo::new("rewrite-squash");
        repo.write("a.txt", "1\n");
        repo.commit("one");
        repo.write("b.txt", "b\n");
        repo.commit("add b");
        repo.write("c.txt", "c\n");
        repo.commit("add c");
        repo.write("d.txt", "d\n");
        repo.commit("add d");
        let first = line(&repo, 2);

        let plan = squash_plan(&repo.0, &first, &head(&repo)).unwrap();
        assert_eq!(plan.commits.len(), 3);
        assert_eq!(plan.message(), "add b\n\nadd c\n\nadd d");

        // An uncommitted change is left alone.
        repo.write("a.txt", "changed\n");
        let last = head(&repo);
        squash(&repo.0, &first, &last, "b, c and d").unwrap();
        assert_eq!(repo.git(&["log", "--format=%s"]).trim(), "b, c and d\none");
        assert_eq!(repo.read("a.txt"), "changed\n");
        for f in ["b.txt", "c.txt", "d.txt"] {
            assert!(repo.git(&["ls-files", f]).contains(f));
        }
    }

    #[test]
    fn squash_problems() {
        let repo = TempRepo::new("rewrite-problems");
        repo.write("a.txt", "1\n");
        repo.commit("one");
        let root = head(&repo);
        repo.write("a.txt", "2\n");
        repo.commit("two");
        assert_eq!(
            squash_plan(&repo.0, &root, &head(&repo)),
            Err(SquashProblem::First)
        );
        assert_eq!(
            squash_plan(&repo.0, &head(&repo), &head(&repo)),
            Err(SquashProblem::OnlyOne)
        );

        repo.write("a.txt", "3\n");
        repo.commit("three");
        repo.write("a.txt", "4\n");
        repo.git(&["add", "a.txt"]);
        assert_eq!(
            squash_plan(&repo.0, &line(&repo, 1), &head(&repo)),
            Err(SquashProblem::Staged)
        );
        repo.git(&["reset", "--quiet", "--hard"]);

        repo.git(&["switch", "--quiet", "-c", "other", &root]);
        repo.write("o.txt", "o\n");
        repo.commit("other");
        let other = head(&repo);
        repo.git(&["switch", "--quiet", "-"]);
        assert_eq!(
            squash_plan(&repo.0, &other, &other),
            Err(SquashProblem::NotOnBranch)
        );
        repo.git(&["merge", "--quiet", "--no-edit", "--no-ff", "other"]);
        assert_eq!(
            squash_plan(&repo.0, &line(&repo, 2), &head(&repo)),
            Err(SquashProblem::Merges)
        );
    }

    #[test]
    fn squash_in_the_middle() {
        let repo = TempRepo::new("rewrite-middle");
        for (i, f) in ["a", "b", "c", "d", "e"].iter().enumerate() {
            repo.write(&format!("{f}.txt"), &format!("{i}\n"));
            repo.commit(&format!("add {f}"));
        }
        // b, c and d into one; e stays on top.
        let (oldest, newest) = (line(&repo, 3), line(&repo, 1));
        let plan = squash_plan(&repo.0, &oldest, &newest).unwrap();
        assert_eq!(plan.message(), "add b\n\nadd c\n\nadd d");
        // Staged and unstaged changes come back after.
        repo.write("a.txt", "edited\n");
        repo.write("e.txt", "staged\n");
        repo.git(&["add", "e.txt"]);
        squash(&repo.0, &oldest, &newest, "b to d").unwrap();
        assert_eq!(
            repo.git(&["log", "--format=%s"]).trim(),
            "add e\nb to d\nadd a"
        );
        assert_eq!(repo.read("a.txt"), "edited\n");
        assert_eq!(repo.read("e.txt"), "staged\n");
        for f in ["b.txt", "c.txt", "d.txt", "e.txt"] {
            assert!(repo.git(&["ls-files", f]).contains(f));
        }
        // Not in order.
        let (top, below) = (head(&repo), line(&repo, 1));
        assert_eq!(
            squash_plan(&repo.0, &top, &below),
            Err(SquashProblem::NotOnBranch)
        );
    }

    #[test]
    fn no_squash_while_a_rebase_is_half_way() {
        let repo = TempRepo::new("squash-in-rebase");
        repo.write("a.txt", "one\n");
        repo.commit("first");
        repo.git(&["branch", "other"]);
        for n in ["two", "three", "four"] {
            repo.write("b.txt", n);
            repo.commit(n);
        }
        repo.write("a.txt", "mine\n");
        repo.commit("mine");
        repo.git(&["switch", "--quiet", "other"]);
        repo.write("a.txt", "theirs\n");
        repo.commit("theirs");
        repo.git(&["switch", "--quiet", "main"]);
        assert_eq!(
            crate::merge::rebase(&repo.0, "other").unwrap(),
            crate::merge::Outcome::Conflicts(1)
        );
        assert!(matches!(
            squash(&repo.0, "HEAD~2", "HEAD~1", "joined"),
            Err(SquashProblem::Git(_))
        ));
        assert!(crate::merge::in_progress(&repo.0.join(".git")).is_some());
    }
}
