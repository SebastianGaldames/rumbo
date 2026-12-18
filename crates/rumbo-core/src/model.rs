use std::path::PathBuf;

/// One commit as shown in the history.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Commit {
    /// Full hexadecimal id.
    pub id: String,
    /// Parent ids; the first one is the branch the commit was made on.
    pub parents: Vec<String>,
    /// First line of the message.
    pub subject: String,
    pub author: String,
    /// The author's email (for their picture; empty when unknown).
    pub email: String,
    /// Commit time as Unix seconds.
    pub time: u64,
}

impl Commit {
    /// The first 7 characters of the id.
    pub fn short_id(&self) -> &str {
        &self.id[..self.id.len().min(7)]
    }
}

/// What a reference is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum RefKind {
    /// A branch in this repository (`refs/heads/*`).
    Local,
    /// A copy of a branch on a remote (`refs/remotes/*`).
    Remote,
    Tag,
}

/// Branch name a ref stands for: remote branches without the remote
/// (`origin/x` -> `x`). Tags keep their name.
pub fn branch_name(r: &Ref) -> &str {
    match r.kind {
        RefKind::Remote => r.name.split_once('/').map_or(r.name.as_str(), |(_, b)| b),
        _ => &r.name,
    }
}

/// A branch or tag and the commit it points to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ref {
    /// Short name: `main`, `origin/main`, `v1.0`.
    pub name: String,
    pub kind: RefKind,
    /// Id of the commit it points to (tags are peeled).
    pub target: String,
}

/// What happened to a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ChangeKind {
    Added,
    Modified,
    Deleted,
    Renamed,
    /// A new file Git does not track yet.
    Untracked,
    /// A file with merge conflicts.
    Conflicted,
}

/// A changed file, in a commit or in the working folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileChange {
    /// Path relative to the repository root, with `/` separators.
    pub path: String,
    /// Previous path of a renamed file.
    pub old_path: Option<String>,
    pub kind: ChangeKind,
}

/// The short status of a repository: enough for a summary row.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RepoSummary {
    pub name: String,
    /// Root of the working folder.
    pub path: PathBuf,
    /// The repository's Git folder (usually `<path>/.git`).
    pub git_dir: PathBuf,
    /// Current branch, or `None` when no branch is checked out (detached).
    pub current_branch: Option<String>,
    /// Commit checked out, if any.
    pub head: Option<String>,
    /// `main`, `master` or `develop`, whichever exists first (locally, or
    /// else on a remote).
    pub base_branch: Option<String>,
    /// Commits on the current branch that the base branch lacks.
    pub ahead: usize,
    /// Commits on the base branch that the current branch lacks.
    pub behind: usize,
    /// Commits not yet pushed to the upstream branch, if there is one.
    pub unpushed: Option<usize>,
    /// Commits on the upstream branch not yet pulled, if there is one.
    pub unpulled: Option<usize>,
    pub changed_files: usize,
}

impl RepoSummary {
    /// Current branch name, or `HEAD` when detached.
    pub fn branch_label(&self) -> &str {
        self.current_branch.as_deref().unwrap_or("HEAD")
    }
}

/// Everything the main view needs about a repository at one moment.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RepoSnapshot {
    pub summary: RepoSummary,
    /// Every commit reachable from a branch, tag or `HEAD`, newest first,
    /// children always before their parents (like `git log --date-order`).
    pub commits: Vec<Commit>,
    pub refs: Vec<Ref>,
    /// Changes in the working folder and the index, not yet committed, one
    /// entry per file.
    pub changes: Vec<FileChange>,
    /// The same changes, split into staged and not staged.
    pub work: WorkingChanges,
}

/// Uncommitted changes split by where they are. A file changed, staged and
/// changed again shows in both lists.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WorkingChanges {
    /// In the index: what the next commit will have.
    pub staged: Vec<FileChange>,
    /// Only in the working folder, including new untracked files.
    pub unstaged: Vec<FileChange>,
}

impl WorkingChanges {
    pub fn is_empty(&self) -> bool {
        self.staged.is_empty() && self.unstaged.is_empty()
    }
}

/// Full information about one commit.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CommitDetail {
    pub id: String,
    pub parents: Vec<String>,
    pub author: String,
    pub email: String,
    pub time: u64,
    /// The author's time zone, in minutes east of UTC.
    pub offset_minutes: i32,
    /// The whole message.
    pub message: String,
    /// Files changed compared to the first parent.
    pub files: Vec<FileChange>,
}

/// The content of one file diff.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileDiff {
    Text(Vec<rumbo_diff::RichLine>),
    Binary,
    /// Too large to compare quickly; holds the larger size in bytes.
    TooLarge(usize),
}
