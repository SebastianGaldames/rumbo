//! Repository models and Git access for Rumbo. No UI code lives here, so
//! everything can be tested without opening a window.
//!
//! - [`read`]: reads history, branches, status and diffs with `gix`.
//! - [`write`]: runs the installed `git` executable (stage, commit, branches,
//!   tags).
//! - [`sync`]: fetch, pull and push through `git` (its credentials and SSH).
//! - [`merge`]: merge, simple rebase, and finishing or cancelling an
//!   operation stopped by conflicts.
//! - [`conflict`]: conflict markers in a file, block by block.
//! - [`stash`]: save, list, apply and drop stashes.
//! - [`history`]: compare two branches; the history of one file.
//! - [`patch`]: diffs of uncommitted files split into blocks to stage.
//! - [`edit`]: editing an uncommitted file in place (line endings kept).
//! - [`problem`]: recognizes git failures to explain them in plain words.
//! - [`setup`]: clone a repository or create a new one.
//! - [`scan`]: finds repositories inside a folder (projects).
//! - [`watch`]: notices outside changes so the view refreshes on its own.
//! - [`account`]: connecting to GitHub (through `gh` or a stored token) to
//!   list the person's repositories and organizations.
//! - [`avatars`]: authors' pictures from GitHub, cached on disk.
//! - [`forge`]: pull requests through `gh` and `glab` (list, view, create,
//!   check out), using their existing logins.
//! - [`tasks`]: the task key a branch name carries (`PROJ-123`) and the
//!   branch name made from a task.
//! - [`jira`]: connecting to Jira Cloud with an email and an API token.

pub mod account;
pub mod avatars;
pub mod conflict;
pub mod edit;
mod error;
pub mod forge;
pub mod git_auth;
pub mod history;
pub mod identity;
pub mod jira;
pub mod merge;
mod model;
pub mod patch;
pub mod problem;
pub mod read;
pub mod rewrite;
pub mod scan;
pub mod setup;
pub mod stash;
pub mod sync;
pub mod tasks;
pub mod watch;
pub mod write;

#[cfg(test)]
mod test_repo;

pub use error::Error;
pub use model::{
    ChangeKind, Commit, CommitDetail, FileChange, FileDiff, Ref, RefKind, RepoSnapshot,
    RepoSummary, WorkingChanges, branch_name,
};
