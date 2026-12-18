//! Recognizes common `git` failures so the app can explain them in plain
//! words. The original text is always kept for people who want it.

use crate::Error;

/// A failure `git` reported, when it is one Rumbo knows how to explain.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    /// Switching would overwrite uncommitted changes in these files.
    LocalChanges(Vec<String>),
    /// Switching would overwrite these new (untracked) files.
    UntrackedFiles(Vec<String>),
    /// The branch has commits no other branch has.
    NotMerged,
    /// A branch or tag with that name already exists.
    AlreadyExists,
    /// The name is not allowed for a branch or tag.
    InvalidName,
    /// The branch is checked out (here or in another worktree).
    BranchInUse,
    /// There is nothing staged to commit.
    NothingToCommit,
    /// Git does not know the author's name or email.
    IdentityUnknown,
    /// A block of changes no longer matches the file (it changed meanwhile).
    PatchDoesNotApply,
    /// Another git process is using the repository (a `.lock` file exists).
    Locked,
    /// A merge or rebase is in progress with unresolved files.
    Unmerged,
    /// Signing the commit or tag failed.
    SigningFailed,
    /// A hook of the repository stopped the operation.
    Hook,
    /// The server did not accept the person's login (HTTPS).
    AuthFailed,
    /// The SSH key was refused or the server is not trusted yet.
    SshFailed,
    /// The server could not be reached.
    Network,
    /// The remote repository does not exist (or is not visible).
    RemoteNotFound,
    /// The branch does not follow a remote branch.
    NoUpstream,
    /// The repository has no remote to send to or bring from.
    NoRemote,
    /// The remote has commits this branch lacks: pull first.
    PushRejected,
    /// Both sides have new commits and git needs to know whether to merge
    /// or rebase.
    PullDiverged,
    /// Uncommitted changes stop the operation (rebase, for example).
    DirtyTree,
    /// No branch is checked out.
    Detached,
    /// Something else; show git's text.
    Unknown,
}

/// The problem behind an error, if recognized.
pub fn of(error: &Error) -> Problem {
    match error {
        Error::Hook(_) => Problem::Hook,
        Error::Git(text) => explain(text),
        _ => Problem::Unknown,
    }
}

/// Recognizes a problem in git's (English) error text.
pub fn explain(text: &str) -> Problem {
    let lower = text.to_lowercase();
    let has = |s: &str| lower.contains(s);
    if has("your local changes to the following files would be overwritten") {
        return Problem::LocalChanges(listed_files(text));
    }
    if has("untracked working tree files would be overwritten") {
        return Problem::UntrackedFiles(listed_files(text));
    }
    if has("is not fully merged") {
        Problem::NotMerged
    } else if has("[rejected]")
        || has("updates were rejected")
        || has("failed to push some refs") && (has("non-fast-forward") || has("fetch first"))
    {
        Problem::PushRejected
    } else if has("divergent branches") || has("not possible to fast-forward") {
        Problem::PullDiverged
    } else if has("there is no tracking information")
        || has("has no upstream branch")
        || has("no upstream configured")
    {
        Problem::NoUpstream
    } else if has("no configured push destination")
        || has("no remote repository specified")
        || has("does not have any remotes")
    {
        Problem::NoRemote
    } else if has("permission denied (publickey")
        || has("host key verification failed")
        || has("no matching host key")
    {
        Problem::SshFailed
    } else if has("authentication failed")
        || has("could not read username")
        || has("could not read password")
        || has("terminal prompts disabled")
        || has("access denied")
        || has("invalid username or password")
        || has("the requested url returned error: 403")
        || has("the requested url returned error: 401")
    {
        Problem::AuthFailed
    } else if has("repository not found")
        || has("does not appear to be a git repository")
        || has("the requested url returned error: 404")
    {
        Problem::RemoteNotFound
    } else if has("could not resolve host")
        || has("unable to access")
        || has("connection timed out")
        || has("connection refused")
        || has("failed to connect")
        || has("network is unreachable")
        || has("could not read from remote repository")
    {
        Problem::Network
    } else if has("you are not currently on a branch") || has("not currently on any branch") {
        Problem::Detached
    } else if has("already exists") && !has(".lock") {
        Problem::AlreadyExists
    } else if has("is not a valid branch name")
        || has("is not a valid tag name")
        || has("not a valid ref name")
        || has("invalid branch name")
    {
        Problem::InvalidName
    } else if has("cannot delete branch") && (has("checked out") || has("used by worktree")) {
        Problem::BranchInUse
    } else if has("nothing to commit")
        || has("no changes added to commit")
        || has("nothing added to commit")
    {
        Problem::NothingToCommit
    } else if has("please tell me who you are")
        || has("author identity unknown")
        || has("empty ident name")
        || has("unable to auto-detect email address")
    {
        Problem::IdentityUnknown
    } else if has("patch does not apply")
        || has("does not match index")
        || has("does not exist in index")
        || has("patch failed")
    {
        Problem::PatchDoesNotApply
    } else if has(".lock': file exists") || has("another git process seems to be running") {
        Problem::Locked
    } else if has("you need to resolve your current index first")
        || has("you have unmerged paths")
        || has("is not possible because you have unmerged files")
    {
        Problem::Unmerged
    } else if has("gpg failed to sign") || has("failed to sign") {
        Problem::SigningFailed
    } else if has("you have unstaged changes")
        || has("your index contains uncommitted changes")
        || has("please commit or stash them")
    {
        Problem::DirtyTree
    } else {
        Problem::Unknown
    }
}

/// The tab-indented file list git prints under some errors.
fn listed_files(text: &str) -> Vec<String> {
    text.lines()
        .filter(|l| l.starts_with('\t'))
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_common_failures() {
        let text = "error: Your local changes to the following files would be overwritten by checkout:\n\ta.txt\n\tsrc/b.rs\nPlease commit your changes or stash them before you switch branches.\nAborting";
        assert_eq!(
            explain(text),
            Problem::LocalChanges(vec!["a.txt".into(), "src/b.rs".into()])
        );
        assert_eq!(
            explain("error: the branch 'x' is not fully merged."),
            Problem::NotMerged
        );
        assert_eq!(
            explain("fatal: a branch named 'x' already exists"),
            Problem::AlreadyExists
        );
        assert_eq!(
            explain("fatal: Unable to create '/r/.git/index.lock': File exists."),
            Problem::Locked
        );
        assert_eq!(
            explain("error: patch failed: a.txt:1\nerror: a.txt: patch does not apply"),
            Problem::PatchDoesNotApply
        );
        assert_eq!(explain("something odd"), Problem::Unknown);
    }

    #[test]
    fn recognizes_remote_failures() {
        let rejected = "To ../remote.git\n ! [rejected]        main -> main (fetch first)\nerror: failed to push some refs to '../remote.git'\nhint: Updates were rejected because the remote contains work that you do not\nhint: have locally.";
        assert_eq!(explain(rejected), Problem::PushRejected);
        assert_eq!(
            explain(
                "hint: You have divergent branches and need to specify how to reconcile them.\nfatal: Need to specify how to reconcile divergent branches."
            ),
            Problem::PullDiverged
        );
        assert_eq!(
            explain("fatal: The current branch topic has no upstream branch."),
            Problem::NoUpstream
        );
        assert_eq!(
            explain("There is no tracking information for the current branch."),
            Problem::NoUpstream
        );
        assert_eq!(
            explain(
                "git@example.com: Permission denied (publickey).\nfatal: Could not read from remote repository."
            ),
            Problem::SshFailed
        );
        assert_eq!(
            explain(
                "fatal: could not read Username for 'https://example.com': terminal prompts disabled"
            ),
            Problem::AuthFailed
        );
        assert_eq!(
            explain(
                "fatal: unable to access 'https://example.invalid/x.git/': Could not resolve host: example.invalid"
            ),
            Problem::Network
        );
        assert_eq!(
            explain("fatal: '/nowhere' does not appear to be a git repository"),
            Problem::RemoteNotFound
        );
        assert_eq!(
            explain(
                "error: cannot rebase: You have unstaged changes.\nerror: Please commit or stash them."
            ),
            Problem::DirtyTree
        );
        assert_eq!(of(&Error::Hook("x".into())), Problem::Hook);
    }
}
