//! Talking to remotes through the installed `git`: fetch, pull and push.
//!
//! Git does the network work, so the person's credential helpers, SSH keys
//! and config keep working. Rumbo never asks for or stores passwords: git
//! runs with `GIT_TERMINAL_PROMPT=0`, and when a login is missing the error
//! is explained (see [`crate::problem`]). Force push is never offered.
//!
//! With GitHub accounts connected, each run against github.com over HTTPS
//! signs in with the right one for the repository (see [`crate::git_auth`]);
//! `logins` are the tokens' logins kept in the settings.

use std::collections::HashMap;
use std::path::Path;

use crate::Error;
use crate::git_auth::{self, GitAuth};
use crate::write::{run, run_progress_as};

/// A callback that receives git's progress lines (in English).
pub type Progress<'a> = &'a (dyn Fn(&str) + Sync);

/// The remote branch a local branch follows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Upstream {
    /// Remote name: `origin`.
    pub remote: String,
    /// Short name of the remote-tracking branch: `origin/main`.
    pub name: String,
}

/// What a push would do, read before pushing.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PushPlan {
    /// Current branch; `None` when detached.
    pub branch: Option<String>,
    pub upstream: Option<Upstream>,
    pub remotes: Vec<String>,
    /// Where a branch without upstream would be published: the configured
    /// `remote.pushDefault`, else `origin`, else the first remote.
    pub default_remote: Option<String>,
    /// Commits to send: compared to the upstream, or, without one, commits
    /// no remote branch has.
    pub ahead: usize,
    /// Commits on the upstream this branch lacks (as of the last fetch).
    pub behind: usize,
}

/// What a fetch brought.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FetchOutcome {
    /// Remote branches and tags that are new or moved.
    pub updated: usize,
    /// Remote branches that were deleted on the remote and pruned here.
    pub removed: usize,
}

/// What a push sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PushOutcome {
    pub commits: usize,
    /// `origin/feature-x`.
    pub target: String,
}

/// How to reconcile when pulling.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PullMode {
    /// Whatever the person's git config says.
    #[default]
    Default,
    Merge,
    Rebase,
}

/// What a pull did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PullOutcome {
    UpToDate,
    /// New commits came in from `from` (`origin/main`).
    Updated {
        commits: usize,
        from: String,
    },
    /// Stopped with conflicts in this many files.
    Conflicts(usize),
}

/// Remote names.
pub fn remotes(repo: &Path) -> Result<Vec<String>, Error> {
    Ok(run(repo, &["remote"])?
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(str::to_string)
        .collect())
}

fn config(repo: &Path, key: &str) -> Option<String> {
    run(repo, &["config", "--get", key])
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

/// The current branch, if one is checked out.
pub fn current_branch(repo: &Path) -> Option<String> {
    run(repo, &["symbolic-ref", "--quiet", "--short", "HEAD"])
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

/// The upstream of the current branch, if any.
pub fn upstream(repo: &Path) -> Option<Upstream> {
    let branch = current_branch(repo)?;
    let name = run(
        repo,
        &["rev-parse", "--abbrev-ref", "--symbolic-full-name", "@{u}"],
    )
    .ok()?
    .trim()
    .to_string();
    if name.is_empty() {
        return None;
    }
    let remote = config(repo, &format!("branch.{branch}.remote"))
        .unwrap_or_else(|| name.split('/').next().unwrap_or_default().to_string());
    Some(Upstream { remote, name })
}

fn count(repo: &Path, args: &[&str]) -> usize {
    run(repo, args)
        .ok()
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(0)
}

/// Reads what a push would do.
pub fn push_plan(repo: &Path) -> Result<PushPlan, Error> {
    let remotes = remotes(repo)?;
    let branch = current_branch(repo);
    let upstream = upstream(repo);
    let default_remote = config(repo, "remote.pushDefault")
        .filter(|r| remotes.contains(r))
        .or_else(|| remotes.iter().find(|r| *r == "origin").cloned())
        .or_else(|| remotes.first().cloned());
    let (ahead, behind) = match &upstream {
        Some(_) => {
            let text = run(
                repo,
                &["rev-list", "--left-right", "--count", "HEAD...@{u}"],
            )
            .unwrap_or_default();
            let mut parts = text.split_whitespace().map(|p| p.parse().unwrap_or(0));
            (parts.next().unwrap_or(0), parts.next().unwrap_or(0))
        }
        None if crate::write::has_head(repo) => (
            count(repo, &["rev-list", "--count", "HEAD", "--not", "--remotes"]),
            0,
        ),
        None => (0, 0),
    };
    Ok(PushPlan {
        branch,
        upstream,
        remotes,
        default_remote,
        ahead,
        behind,
    })
}

/// Remote branches and tags with the commit each points to.
fn remote_refs(repo: &Path) -> HashMap<String, String> {
    run(
        repo,
        &[
            "for-each-ref",
            "--format=%(refname) %(objectname)",
            "refs/remotes",
            "refs/tags",
        ],
    )
    .unwrap_or_default()
    .lines()
    .filter_map(|l| l.split_once(' '))
    .filter(|(name, _)| !name.ends_with("/HEAD"))
    .map(|(n, id)| (n.to_string(), id.to_string()))
    .collect()
}

fn no_remote() -> Error {
    Error::Git("fatal: this repository does not have any remotes".into())
}

/// Runs a git command that talks to `remote` (or the upstream's remote),
/// signed in with the connected account for it. When git refuses that
/// account, it runs again with the person's own credentials.
fn remote_run(
    repo: &Path,
    remote: Option<&str>,
    logins: &[String],
    write: bool,
    args: &[&str],
    progress: Progress<'_>,
) -> Result<crate::write::Output, Error> {
    let auth: Option<GitAuth> = git_auth::for_repo(repo, remote, logins, write);
    let output = run_progress_as(repo, args, auth.as_ref(), progress)?;
    if output.success || auth.is_none() {
        return Ok(output);
    }
    use crate::problem::{Problem, explain};
    match explain(&output.combined()) {
        Problem::AuthFailed | Problem::RemoteNotFound => {
            let name = remote
                .map(str::to_string)
                .or_else(|| upstream(repo).map(|u| u.remote))
                .unwrap_or_else(|| "origin".into());
            if let Ok(url) = run(repo, &["remote", "get-url", &name]) {
                git_auth::forget(url.trim());
            }
            run_progress_as(repo, args, None, progress)
        }
        _ => Ok(output),
    }
}

fn checked(output: crate::write::Output) -> Result<crate::write::Output, Error> {
    if output.success {
        Ok(output)
    } else {
        Err(Error::Git(output.combined()))
    }
}

/// Brings new commits, branches and tags from every remote, and forgets
/// remote branches that were deleted there. Changes no local branch.
pub fn fetch(
    repo: &Path,
    logins: &[String],
    progress: Progress<'_>,
) -> Result<FetchOutcome, Error> {
    if remotes(repo)?.is_empty() {
        return Err(no_remote());
    }
    let before = remote_refs(repo);
    checked(remote_run(
        repo,
        None,
        logins,
        false,
        &["fetch", "--all", "--prune", "--progress"],
        progress,
    )?)?;
    let after = remote_refs(repo);
    let updated = after
        .iter()
        .filter(|(name, id)| before.get(*name) != Some(*id))
        .count();
    let removed = before.keys().filter(|n| !after.contains_key(*n)).count();
    Ok(FetchOutcome { updated, removed })
}

/// Files with unresolved conflicts.
pub fn conflicted_files(repo: &Path) -> Vec<String> {
    run(repo, &["diff", "--name-only", "--diff-filter=U", "-z"])
        .unwrap_or_default()
        .split('\0')
        .filter(|p| !p.is_empty())
        .map(str::to_string)
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect()
}

fn head(repo: &Path) -> Option<String> {
    run(repo, &["rev-parse", "--verify", "--quiet", "HEAD"])
        .ok()
        .map(|s| s.trim().to_string())
}

/// Brings the upstream's new commits into the current branch, merging or
/// rebasing as the person's git config (or `mode`) says.
pub fn pull(
    repo: &Path,
    logins: &[String],
    mode: PullMode,
    progress: Progress<'_>,
) -> Result<PullOutcome, Error> {
    if current_branch(repo).is_none() {
        return Err(Error::Git(
            "fatal: You are not currently on a branch.".into(),
        ));
    }
    let Some(up) = upstream(repo) else {
        return Err(Error::Git(
            "There is no tracking information for the current branch.".into(),
        ));
    };
    let before = head(repo);
    let mut args = vec!["pull", "--progress"];
    match mode {
        PullMode::Default => {}
        PullMode::Merge => args.push("--no-rebase"),
        PullMode::Rebase => args.push("--rebase"),
    }
    let output = remote_run(repo, None, logins, false, &args, progress)?;
    if !output.success {
        let conflicts = conflicted_files(repo).len();
        if conflicts > 0 {
            return Ok(PullOutcome::Conflicts(conflicts));
        }
        return Err(Error::Git(output.combined()));
    }
    let after = head(repo);
    if before == after {
        return Ok(PullOutcome::UpToDate);
    }
    let commits = match &before {
        Some(b) => count(repo, &["rev-list", "--count", &format!("{b}..@{{u}}")]),
        None => count(repo, &["rev-list", "--count", "HEAD"]),
    };
    Ok(PullOutcome::Updated {
        commits,
        from: up.name,
    })
}

/// Sends the current branch's commits to its upstream. A branch without
/// upstream fails with [`crate::problem::Problem::NoUpstream`]: offer
/// [`publish`] instead. Never forces.
pub fn push(repo: &Path, logins: &[String], progress: Progress<'_>) -> Result<PushOutcome, Error> {
    let plan = push_plan(repo)?;
    let Some(branch) = plan.branch else {
        return Err(Error::Git(
            "fatal: You are not currently on a branch.".into(),
        ));
    };
    let Some(up) = plan.upstream else {
        return Err(Error::Git(format!(
            "fatal: The current branch {branch} has no upstream branch."
        )));
    };
    checked(remote_run(
        repo,
        Some(&up.remote),
        logins,
        true,
        &["push", "--progress"],
        progress,
    )?)?;
    Ok(PushOutcome {
        commits: plan.ahead,
        target: up.name,
    })
}

/// Sends the current branch to `remote` under the same name and makes it
/// the branch's upstream (`git push -u`).
pub fn publish(
    repo: &Path,
    logins: &[String],
    remote: &str,
    progress: Progress<'_>,
) -> Result<PushOutcome, Error> {
    let plan = push_plan(repo)?;
    let Some(branch) = plan.branch else {
        return Err(Error::Git(
            "fatal: You are not currently on a branch.".into(),
        ));
    };
    if !plan.remotes.iter().any(|r| r == remote) {
        return Err(no_remote());
    }
    checked(remote_run(
        repo,
        Some(remote),
        logins,
        true,
        &["push", "--progress", "--set-upstream", remote, &branch],
        progress,
    )?)?;
    Ok(PushOutcome {
        commits: plan.ahead,
        target: format!("{remote}/{branch}"),
    })
}

/// The commit a branch is at on `remote` now, or `None` if it is not there.
pub fn remote_branch(
    repo: &Path,
    logins: &[String],
    remote: &str,
    branch: &str,
) -> Result<Option<String>, Error> {
    let full = format!("refs/heads/{branch}");
    let args = ["ls-remote", remote, &full];
    let out = checked(remote_run(
        repo,
        Some(remote),
        logins,
        false,
        &args,
        &|_| {},
    )?)?;
    let mut lines = out.stdout.lines().filter_map(|l| l.split_once('\t'));
    Ok(lines
        .find(|(_, name)| *name == full)
        .map(|(id, _)| id.to_string()))
}

/// Deletes a branch from `remote`, only if it is still at commit `at`.
pub fn delete_remote_branch(
    repo: &Path,
    logins: &[String],
    remote: &str,
    branch: &str,
    at: &str,
) -> Result<(), Error> {
    let lease = format!("--force-with-lease=refs/heads/{branch}:{at}");
    let gone = format!(":refs/heads/{branch}");
    let args = ["push", "--progress", &lease, remote, &gone];
    checked(remote_run(
        repo,
        Some(remote),
        logins,
        true,
        &args,
        &|_| {},
    )?)
    .map(drop)
}

/// Sends tags to `remote`: all of them, or only `tag`.
pub fn push_tags(
    repo: &Path,
    logins: &[String],
    remote: &str,
    tag: Option<&str>,
    progress: Progress<'_>,
) -> Result<(), Error> {
    let tag_ref = tag.map(|t| format!("refs/tags/{t}"));
    let mut args = vec!["push", "--progress", remote];
    match &tag_ref {
        Some(r) => args.push(r),
        None => args.push("--tags"),
    }
    checked(remote_run(
        repo,
        Some(remote),
        logins,
        true,
        &args,
        progress,
    )?)
    .map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::problem::{Problem, explain};
    use crate::test_repo::TempRepo;

    fn quiet(_: &str) {}

    /// A bare remote with one commit on main, and two clones of it.
    fn setup(name: &str) -> (TempRepo, TempRepo, TempRepo) {
        let remote = TempRepo::bare(&format!("{name}-remote"));
        let seed = TempRepo::clone_of(&format!("{name}-seed"), &remote);
        seed.write("a.txt", "one\n");
        seed.commit("first");
        seed.git(&["push", "--quiet", "origin", "main"]);
        let a = TempRepo::clone_of(&format!("{name}-a"), &remote);
        let b = TempRepo::clone_of(&format!("{name}-b"), &remote);
        drop(seed);
        (remote, a, b)
    }

    #[test]
    fn fetch_pull_and_push() {
        let (_remote, a, b) = setup("sync");
        a.write("a.txt", "one\ntwo\n");
        a.commit("second");
        a.write("b.txt", "b\n");
        a.commit("third");

        let plan = push_plan(&a.0).unwrap();
        assert_eq!(plan.ahead, 2);
        assert_eq!(plan.upstream.as_ref().unwrap().name, "origin/main");
        let lines = std::sync::Mutex::new(Vec::new());
        let collect = |l: &str| lines.lock().unwrap().push(l.to_string());
        let out = push(&a.0, &[], &collect).unwrap();
        assert_eq!(out.commits, 2);
        assert_eq!(out.target, "origin/main");

        // b sees the new commits after a fetch, then pulls them.
        let fetched = fetch(&b.0, &[], &quiet).unwrap();
        assert_eq!(fetched.updated, 1);
        assert_eq!(push_plan(&b.0).unwrap().behind, 2);
        assert_eq!(fetch(&b.0, &[], &quiet).unwrap(), FetchOutcome::default());
        match pull(&b.0, &[], PullMode::Default, &quiet).unwrap() {
            PullOutcome::Updated { commits, from } => {
                assert_eq!(commits, 2);
                assert_eq!(from, "origin/main");
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(b.read("b.txt"), "b\n");
        assert_eq!(
            pull(&b.0, &[], PullMode::Default, &quiet).unwrap(),
            PullOutcome::UpToDate
        );
    }

    #[test]
    fn publish_a_new_branch() {
        let (remote, a, _b) = setup("publish");
        a.git(&["switch", "--quiet", "-c", "feature-x"]);
        a.write("f.txt", "f\n");
        a.commit("feature");
        let plan = push_plan(&a.0).unwrap();
        assert!(plan.upstream.is_none());
        assert_eq!(plan.default_remote.as_deref(), Some("origin"));
        assert_eq!(plan.ahead, 1);
        let err = push(&a.0, &[], &quiet).unwrap_err();
        assert_eq!(explain(&err.to_string()), Problem::NoUpstream);

        let out = publish(&a.0, &[], "origin", &quiet).unwrap();
        assert_eq!(out.target, "origin/feature-x");
        assert_eq!(out.commits, 1);
        assert_eq!(upstream(&a.0).unwrap().name, "origin/feature-x");
        assert!(
            remote
                .git(&["branch", "--list", "feature-x"])
                .contains("feature-x")
        );

        a.git(&["tag", "v1"]);
        push_tags(&a.0, &[], "origin", None, &quiet).unwrap();
        assert!(remote.git(&["tag", "--list"]).contains("v1"));
    }

    #[test]
    fn rejected_push_and_diverged_pull_are_explained() {
        let (_remote, a, b) = setup("rejected");
        a.write("a.txt", "from a\n");
        a.commit("a's change");
        push(&a.0, &[], &quiet).unwrap();
        b.write("c.txt", "from b\n");
        b.commit("b's change");
        let err = push(&b.0, &[], &quiet).unwrap_err();
        assert_eq!(explain(&err.to_string()), Problem::PushRejected);

        // With fast-forward only, git refuses and asks for a decision.
        b.git(&["config", "pull.ff", "only"]);
        let err = pull(&b.0, &[], PullMode::Default, &quiet).unwrap_err();
        assert_eq!(explain(&err.to_string()), Problem::PullDiverged);

        // Choosing to merge works and the push goes through.
        match pull(&b.0, &[], PullMode::Merge, &quiet).unwrap() {
            PullOutcome::Updated { commits, .. } => assert_eq!(commits, 1),
            other => panic!("{other:?}"),
        }
        b.git(&["config", "--unset", "pull.ff"]);
        let out = push(&b.0, &[], &quiet).unwrap();
        assert_eq!(out.commits, 2);
    }

    #[test]
    fn pull_with_conflicts_stops() {
        let (_remote, a, b) = setup("pull-conflict");
        a.write("a.txt", "theirs\n");
        a.commit("theirs");
        push(&a.0, &[], &quiet).unwrap();
        b.write("a.txt", "mine\n");
        b.commit("mine");
        assert_eq!(
            pull(&b.0, &[], PullMode::Merge, &quiet).unwrap(),
            PullOutcome::Conflicts(1)
        );
        assert_eq!(conflicted_files(&b.0), vec!["a.txt".to_string()]);
        let state = crate::merge::in_progress(&b.0.join(".git")).unwrap();
        assert_eq!(state.subject.as_deref(), Some("main"));
        assert!(state.from_remote);
    }

    #[test]
    fn no_remote_is_explained() {
        let repo = TempRepo::new("no-remote");
        repo.write("a.txt", "a\n");
        repo.commit("first");
        let err = fetch(&repo.0, &[], &quiet).unwrap_err();
        assert_eq!(explain(&err.to_string()), Problem::NoRemote);
        let err = pull(&repo.0, &[], PullMode::Default, &quiet).unwrap_err();
        assert_eq!(explain(&err.to_string()), Problem::NoUpstream);
    }
}
