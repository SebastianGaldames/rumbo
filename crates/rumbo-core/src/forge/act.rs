//! Changing a pull request: comments, reviews, merging, closing, editing,
//! running its failed checks again and deleting its branch afterwards.
//! Each is one or a few runs of `gh` or `glab`; branches are deleted with
//! `git`. Nothing here overrides a rule of the repository.

use std::path::Path;

use serde_json::Value;

use super::gitlab::encode_path;
use super::{
    Filter, Forge, ForgeError, Kind, MergeState, PrDetail, PrState, PullRequest, github, gitlab,
};
use crate::write;

/// How the commits get into the base branch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MergeMethod {
    /// All of them, joined by a merge commit.
    Merge,
    /// As a single new commit.
    Squash,
    /// Copied one by one on top of the base branch.
    Rebase,
}

/// Something to do to a pull request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Comment(String),
    /// With a text, or an empty one.
    Approve(String),
    RequestChanges(String),
    /// Only if its last commit is still `head`, the one the person saw.
    Merge {
        method: MergeMethod,
        head: String,
    },
    Close,
    Reopen,
    /// No longer a draft.
    Ready,
    /// Back to a draft.
    Draft,
    Edit {
        title: String,
        body: String,
    },
    /// Into another base branch.
    Retarget(String),
}

/// Whether the forge's tool can ask for changes (`glab` cannot).
pub fn can_request_changes(kind: Kind) -> bool {
    kind == Kind::GitHub
}

/// The command lines of an action, in order.
pub(crate) fn args(forge: &Forge, number: u64, action: &Action) -> Vec<Vec<String>> {
    let (n, repo) = (number.to_string(), forge.repo_arg());
    let gh = forge.kind == Kind::GitHub;
    let item = if gh { "pr" } else { "mr" };
    let cmd = |verb: &str, rest: &[&str]| -> Vec<String> {
        [item, verb, &n, "-R", &repo]
            .iter()
            .chain(rest)
            .map(|a| a.to_string())
            .collect()
    };
    let comment = |text: &str| match gh {
        true => cmd("comment", &["--body", text]),
        false => cmd("note", &["--message", text]),
    };
    let one = |c: Vec<String>| vec![c];
    match action {
        Action::Comment(text) => one(comment(text)),
        Action::Approve(text) if gh && text.is_empty() => one(cmd("review", &["--approve"])),
        Action::Approve(text) if gh => one(cmd("review", &["--approve", "--body", text])),
        Action::Approve(text) => {
            let mut all = one(cmd("approve", &[]));
            if !text.is_empty() {
                all.push(comment(text));
            }
            all
        }
        Action::RequestChanges(text) => one(cmd("review", &["--request-changes", "--body", text])),
        Action::Merge { method, head } if gh => {
            let how = match method {
                MergeMethod::Merge => "--merge",
                MergeMethod::Squash => "--squash",
                MergeMethod::Rebase => "--rebase",
            };
            one(cmd("merge", &[how, "--match-head-commit", head]))
        }
        Action::Merge { method, head } => {
            let mut rest = vec!["--yes", "--auto-merge=false", "--sha", head.as_str()];
            match method {
                MergeMethod::Merge => {}
                MergeMethod::Squash => rest.push("--squash"),
                MergeMethod::Rebase => rest.push("--rebase"),
            }
            one(cmd("merge", &rest))
        }
        Action::Close => one(cmd("close", &[])),
        Action::Reopen => one(cmd("reopen", &[])),
        Action::Ready if gh => one(cmd("ready", &[])),
        Action::Draft if gh => one(cmd("ready", &["--undo"])),
        Action::Ready => one(cmd("update", &["--ready"])),
        Action::Draft => one(cmd("update", &["--draft"])),
        Action::Edit { title, body } if gh => one(cmd("edit", &["--title", title, "--body", body])),
        Action::Edit { title, body } => {
            one(cmd("update", &["--title", title, "--description", body]))
        }
        Action::Retarget(base) if gh => one(cmd("edit", &["--base", base])),
        Action::Retarget(base) => one(cmd("update", &["--target-branch", base])),
    }
}

pub(super) fn run(forge: &Forge, repo: &Path, args: &[String]) -> Result<String, ForgeError> {
    let out = forge
        .runner
        .run(forge.kind, repo, args)
        .map_err(|e| ForgeError::new(forge, &e))?;
    if out.success {
        Ok(out.stdout)
    } else {
        Err(ForgeError::new(forge, &out.combined()))
    }
}

/// Does `action`.
pub fn act(forge: &Forge, repo: &Path, number: u64, action: &Action) -> Result<(), ForgeError> {
    for a in args(forge, number, action) {
        run(forge, repo, &a)?;
    }
    Ok(())
}

/// What the repository allows when merging.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergeOptions {
    /// At least one, the usual one first.
    pub methods: Vec<MergeMethod>,
    /// The forge deletes merged branches by itself.
    pub deletes_branch: bool,
}

/// Asks the repository's rules. What cannot be read is taken as allowed:
/// the forge has the last word when merging.
pub fn merge_options(forge: &Forge, repo: &Path) -> MergeOptions {
    let read = |args: &[&str]| -> Value {
        let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
        run(forge, repo, &args)
            .ok()
            .and_then(|t| serde_json::from_str(t.trim()).ok())
            .unwrap_or_default()
    };
    let (mut methods, deletes_branch) = match forge.kind {
        Kind::GitHub => {
            let v = read(&[
                "repo",
                "view",
                &forge.repo_arg(),
                "--json",
                "mergeCommitAllowed,squashMergeAllowed,rebaseMergeAllowed,deleteBranchOnMerge",
            ]);
            let on = |key: &str| v[key] != false;
            let all = [
                (MergeMethod::Merge, on("mergeCommitAllowed")),
                (MergeMethod::Squash, on("squashMergeAllowed")),
                (MergeMethod::Rebase, on("rebaseMergeAllowed")),
            ];
            let methods: Vec<_> = all.into_iter().filter(|(_, on)| *on).collect();
            (methods, v["deleteBranchOnMerge"] == true)
        }
        Kind::GitLab => {
            let path = format!("projects/{}", encode_path(&forge.path));
            let v = read(&["api", &path, "--hostname", &forge.host]);
            let all = [
                (MergeMethod::Merge, v["squash_option"] != "always"),
                (MergeMethod::Squash, v["squash_option"] != "never"),
            ];
            let methods: Vec<_> = all.into_iter().filter(|(_, on)| *on).collect();
            (methods, false)
        }
    };
    if methods.is_empty() {
        methods.push((MergeMethod::Merge, true));
    }
    MergeOptions {
        methods: methods.into_iter().map(|(m, _)| m).collect(),
        deletes_branch,
    }
}

/// Open pull requests that go into `branch`: those made on top of another.
pub fn dependents(
    forge: &Forge,
    repo: &Path,
    branch: &str,
) -> Result<Vec<PullRequest>, ForgeError> {
    let (mut args, flag) = match forge.kind {
        Kind::GitHub => (github::list_args(forge, Filter::Open), "--base"),
        Kind::GitLab => (gitlab::list_args(forge, Filter::Open), "--target-branch"),
    };
    args.extend([flag.to_string(), branch.to_string()]);
    let text = run(forge, repo, &args)?;
    let list = match forge.kind {
        Kind::GitHub => github::parse_list(&text),
        Kind::GitLab => gitlab::parse_list(&text),
    };
    let list = list.map_err(|e| ForgeError::new(forge, &e))?;
    Ok(list.into_iter().filter(|p| p.base == branch).collect())
}

/// Whether the pull request is merged now. Merging may only put it in a
/// queue, and then its branch is still needed.
pub fn is_merged(forge: &Forge, repo: &Path, number: u64) -> Result<bool, ForgeError> {
    let args = match forge.kind {
        Kind::GitHub => github::view_args(forge, number),
        Kind::GitLab => gitlab::view_args(forge, number),
    };
    let text = run(forge, repo, &args)?;
    let v: Value = serde_json::from_str(text.trim()).unwrap_or_default();
    let pr = match forge.kind {
        Kind::GitHub => github::parse_pr(&v),
        Kind::GitLab => gitlab::parse_mr(&v),
    };
    Ok(pr.is_some_and(|p| p.state == PrState::Merged))
}

/// Runs the failed checks again (GitHub Actions). `runs` are the numbers
/// of [`super::Check::run`].
pub fn rerun_failed(forge: &Forge, repo: &Path, runs: &[u64]) -> Result<(), ForgeError> {
    for id in runs {
        let args = ["run", "rerun", &id.to_string(), "--failed", "-R"].map(String::from);
        let args: Vec<String> = args.into_iter().chain([forge.repo_arg()]).collect();
        run(forge, repo, &args)?;
    }
    Ok(())
}

/// What happened to the local branch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Local {
    /// There was none.
    None,
    Deleted,
    /// Left alone: it has commits of its own, or git could not leave it.
    Kept,
}

/// The branch of a finished pull request, deleted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cleaned {
    pub local: Local,
    /// Pull requests that went into it and now go into its base.
    pub moved: Vec<u64>,
}

/// Why the branch was not deleted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotDeleted {
    /// It is in someone else's copy of the repository, or it is a main
    /// branch.
    NotOurs,
    /// Someone pushed to it after the pull request ended.
    Moved,
    /// Open pull requests go into it, and its changes were not merged.
    Needed(Vec<u64>),
    Forge(ForgeError),
    Git(String),
}

/// Whether the branch may be deleted once the pull request is over.
pub fn can_delete_branch(repo: &Path, forge: &Forge, detail: &PrDetail) -> bool {
    let head = detail.pr.head.as_str();
    !detail.cross
        && !head.is_empty()
        && head != detail.pr.base
        && !matches!(head, "main" | "master" | "develop" | "trunk")
        && super::default_branch(repo, &forge.remote).as_deref() != Some(head)
}

/// Deletes the branch of a merged or closed pull request, on the remote and
/// here. Before that, the open pull requests that go into it are pointed to
/// its base: a forge may close them when their base disappears. The remote
/// one goes only if it is still at the commit the person saw, and the local
/// one only if the merge has all its commits.
pub fn delete_branch(
    forge: &Forge,
    repo: &Path,
    logins: &[String],
    detail: &PrDetail,
    merged: bool,
) -> Result<Cleaned, NotDeleted> {
    if !can_delete_branch(repo, forge, detail) || detail.head_oid.is_empty() {
        return Err(NotDeleted::NotOurs);
    }
    let (head, base) = (&detail.pr.head, &detail.pr.base);
    let above = dependents(forge, repo, head).map_err(NotDeleted::Forge)?;
    let numbers: Vec<u64> = above.iter().map(|p| p.number).collect();
    if !merged && !numbers.is_empty() {
        return Err(NotDeleted::Needed(numbers));
    }
    let git = |e: crate::Error| NotDeleted::Git(e.to_string());
    let there = crate::sync::remote_branch(repo, logins, &forge.remote, head).map_err(git)?;
    if there.as_ref().is_some_and(|id| *id != detail.head_oid) {
        return Err(NotDeleted::Moved);
    }
    for n in &numbers {
        act(forge, repo, *n, &Action::Retarget(base.clone())).map_err(NotDeleted::Forge)?;
    }
    if there.is_some() {
        crate::sync::delete_remote_branch(repo, logins, &forge.remote, head, &detail.head_oid)
            .map_err(git)?;
    }
    Ok(Cleaned {
        local: delete_local(repo, head, base, &detail.head_oid, merged),
        moved: numbers,
    })
}

fn delete_local(repo: &Path, head: &str, base: &str, oid: &str, merged: bool) -> Local {
    let full = format!("refs/heads/{head}");
    let id = |name: &str| write::run(repo, &["rev-parse", "--verify", "--quiet", name]).ok();
    if id(&full).is_none() {
        return Local::None;
    }
    // Nothing is lost: the merge took everything it has.
    let inside = write::run(repo, &["merge-base", "--is-ancestor", &full, oid]).is_ok();
    if !merged || !inside {
        return Local::Kept;
    }
    if crate::sync::current_branch(repo).as_deref() == Some(head)
        && (id(&format!("refs/heads/{base}")).is_none()
            || write::switch_branch(repo, base).is_err())
    {
        return Local::Kept;
    }
    match write::delete_branch(repo, head, true) {
        Ok(()) => Local::Deleted,
        Err(_) => Local::Kept,
    }
}

impl MergeState {
    /// From GitHub's `mergeable` and `mergeStateStatus`.
    pub(crate) fn of_github(mergeable: &str, status: &str) -> Self {
        match (mergeable, status) {
            ("CONFLICTING", _) | (_, "DIRTY") => MergeState::Conflicts,
            (_, "BLOCKED") => MergeState::Blocked,
            (_, "BEHIND") => MergeState::Behind,
            ("MERGEABLE", _) => MergeState::Ready,
            _ => MergeState::Unknown,
        }
    }

    /// From GitLab's `detailed_merge_status`.
    pub(crate) fn of_gitlab(status: &str) -> Self {
        match status {
            "mergeable" => MergeState::Ready,
            "conflict" | "broken_status" => MergeState::Conflicts,
            "need_rebase" => MergeState::Behind,
            "" | "unchecked" | "checking" | "preparing" | "approvals_syncing" => {
                MergeState::Unknown
            }
            _ => MergeState::Blocked,
        }
    }
}
