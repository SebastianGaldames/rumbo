//! Pull requests (GitHub) and merge requests (GitLab) through the installed
//! `gh` and `glab` and the logins the person already has in them. Rumbo
//! never reads or stores tokens: it runs the tools without prompts and reads
//! their JSON output.
//!
//! - [`detect`]: which forge a repository uses (from its remotes) and
//!   whether its tool is installed and logged in.
//! - [`list`], [`view`], [`create`], [`checkout`]: the pull request work.
//! - [`act()`]: comments, reviews, merging and the rest that changes one.
//!
//! Nothing here runs unless asked: the views only call it when the person
//! opens the pull request section or refreshes it.
//!
//! For tests and screenshots, `RUMBO_FORGE_FAKE=<folder>` makes every call
//! read recorded answers from that folder instead of running `gh` or `glab`
//! (see [`tool`]).

mod act;
mod diff;
mod github;
mod gitlab;
mod runs;
mod time;
pub mod tool;
mod url;

use std::fmt;
use std::path::Path;

use crate::Commit;

pub use act::{
    Action, Cleaned, Local, MergeMethod, MergeOptions, NotDeleted, act, can_delete_branch,
    can_request_changes, delete_branch, dependents, is_merged, merge_options, rerun_failed,
};
pub use diff::{PrFile, split_diff};
pub use runs::{Job, Run, RunState, Step, cancel_run, failed_log, rerun, run_detail, runs};
pub use time::parse_time;
pub use tool::Runner;
pub use url::{RemoteUrl, parse_remote_url};

/// A code hosting service Rumbo can talk to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    /// GitHub (github.com or GitHub Enterprise), through `gh`.
    GitHub,
    /// GitLab (gitlab.com or self-hosted), through `glab`.
    GitLab,
}

impl Kind {
    /// The command line tool for this forge.
    pub fn tool(self) -> &'static str {
        match self {
            Kind::GitHub => "gh",
            Kind::GitLab => "glab",
        }
    }

    /// The service name, for messages.
    pub fn name(self) -> &'static str {
        match self {
            Kind::GitHub => "GitHub",
            Kind::GitLab => "GitLab",
        }
    }

    /// Where to get the tool.
    pub fn install_url(self) -> &'static str {
        match self {
            Kind::GitHub => "https://cli.github.com",
            Kind::GitLab => "https://gitlab.com/gitlab-org/cli",
        }
    }

    /// The command the person runs in a terminal to log in to `host`.
    pub fn login_command(self, host: &str) -> String {
        let default = match self {
            Kind::GitHub => "github.com",
            Kind::GitLab => "gitlab.com",
        };
        if host.is_empty() || host == default {
            format!("{} auth login", self.tool())
        } else {
            format!("{} auth login --hostname {host}", self.tool())
        }
    }
}

/// The forge of a repository, ready to use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Forge {
    pub kind: Kind,
    /// `github.com`, `gitlab.example.com`...
    pub host: String,
    /// `owner/repo` (GitLab may nest groups: `group/sub/repo`).
    pub path: String,
    /// The git remote it came from (`origin`).
    pub remote: String,
    /// The account the tool is logged in with, when it says.
    pub login: Option<String>,
    /// Other accounts the tool has for this host (`gh` keeps several, one
    /// active at a time).
    pub others: Vec<String>,
    pub runner: Runner,
}

impl Forge {
    /// How the tool's `--repo` option names this repository.
    pub fn repo_arg(&self) -> String {
        match self.kind {
            Kind::GitHub if self.host == "github.com" => self.path.clone(),
            Kind::GitHub => format!("{}/{}", self.host, self.path),
            Kind::GitLab if self.host == "gitlab.com" => self.path.clone(),
            Kind::GitLab => format!("https://{}/{}", self.host, self.path),
        }
    }

    /// The repository's page on the forge.
    pub fn web_url(&self) -> String {
        format!("https://{}/{}", self.host, self.path)
    }
}

/// Why pull requests are not available for a repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unavailable {
    /// The repository has no remotes.
    NoRemote,
    /// No remote is on GitHub or GitLab; holds the first remote's host (or
    /// its URL when it is not a web address, such as a folder).
    NotForge(String),
    /// The tool for this forge is not installed.
    NotInstalled { kind: Kind, host: String },
    /// The tool is installed but not logged in to this host.
    NotLoggedIn { kind: Kind, host: String },
}

/// State of a pull request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrState {
    Open,
    Closed,
    Merged,
}

/// What reviewers said, as far as the forge tells.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Review {
    /// Nothing known or nothing required.
    None,
    /// Waiting for a required review.
    Required,
    Approved,
    ChangesRequested,
}

/// Result of the checks (CI) on the latest commit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Checks {
    /// No checks ran.
    None,
    Pending,
    Passing,
    Failing,
    /// None failed, but some were stopped before they ended.
    Cancelled,
}

/// One pull request (or GitLab merge request) as listed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullRequest {
    pub number: u64,
    pub title: String,
    /// Login (username) of the author.
    pub author: String,
    pub state: PrState,
    pub draft: bool,
    /// Branch with the changes.
    pub head: String,
    /// Branch it goes into.
    pub base: String,
    /// Unix seconds.
    pub created: u64,
    pub updated: u64,
    pub review: Review,
    /// Approvals, when the forge tells.
    pub approvals: Option<usize>,
    pub checks: Checks,
    /// The pull request's page.
    pub url: String,
}

/// Whether the forge would merge it now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MergeState {
    Ready,
    /// Its changes clash with the base branch.
    Conflicts,
    /// A rule of the repository is not met (a review, a check).
    Blocked,
    /// The base branch has commits it lacks, and the rules want them.
    Behind,
    /// Not known yet.
    Unknown,
}

/// How one check ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckResult {
    Passed,
    Failed,
    /// Stopped before it ended: not a fault of the code.
    Cancelled,
    Skipped,
    Running,
}

/// One check of the latest commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Check {
    pub name: String,
    /// The workflow it belongs to, if any.
    pub group: String,
    pub result: CheckResult,
    pub url: String,
    /// The GitHub Actions run, to run it again.
    pub run: Option<u64>,
}

/// What a comment is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TalkKind {
    Comment,
    Approved,
    ChangesRequested,
    /// A review that neither approves nor asks for changes.
    Reviewed,
    /// About a line of a file.
    Line {
        path: String,
        line: Option<u64>,
    },
}

/// A comment or a review.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Talk {
    pub author: String,
    /// Unix seconds.
    pub time: u64,
    /// Markdown; a review may have none.
    pub body: String,
    pub kind: TalkKind,
}

/// A pull request with its description, commits and files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrDetail {
    pub pr: PullRequest,
    /// The description, in Markdown.
    pub body: String,
    /// Comments and reviews, oldest first.
    pub talk: Vec<Talk>,
    pub checks: Vec<Check>,
    pub merge: MergeState,
    /// The last commit of its branch.
    pub head_oid: String,
    /// Its branch is in another copy of the repository (a fork).
    pub cross: bool,
    /// Oldest first, as the forge lists them.
    pub commits: Vec<Commit>,
    pub files: Vec<PrFile>,
    /// Why the diff could not be read (the rest is still shown).
    pub diff_error: Option<ForgeError>,
}

/// Which pull requests to list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Filter {
    /// Every open one.
    #[default]
    Open,
    /// Open ones by the logged in account.
    Mine,
}

/// A pull request to create.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewPr {
    pub title: String,
    pub body: String,
    /// Branch with the changes (already on the remote).
    pub head: String,
    /// Branch it goes into.
    pub base: String,
    pub draft: bool,
}

/// A pull request just created.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Created {
    pub number: Option<u64>,
    pub url: String,
}

/// What went wrong, in terms a person can act on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Problem {
    /// The tool is not installed (or could not start).
    NotInstalled,
    /// Not logged in, or the login expired: run the login command.
    NotLoggedIn,
    /// The forge could not be reached.
    Network,
    /// The account may not do this.
    NoPermission,
    /// The pull request or repository was not found.
    NotFound,
    /// A pull request for this branch already exists.
    AlreadyExists,
    /// The branch is not on the remote yet.
    NotPushed,
    /// Nobody can approve their own pull request.
    OwnPr,
    /// The forge does not let it be merged as it is.
    NotMergeable,
    /// Its branch got new commits since it was read.
    HeadChanged,
    Unknown,
}

/// A failure of `gh` or `glab`, with what it printed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForgeError {
    pub kind: Kind,
    pub host: String,
    pub problem: Problem,
    /// The tool's own words.
    pub raw: String,
}

impl ForgeError {
    pub(crate) fn new(forge: &Forge, raw: &str) -> Self {
        Self::from_text(forge.kind, &forge.host, raw)
    }

    pub(crate) fn from_text(kind: Kind, host: &str, raw: &str) -> Self {
        Self {
            kind,
            host: host.to_string(),
            problem: explain(raw),
            raw: raw.trim().to_string(),
        }
    }

    /// The command to log in again, for [`Problem::NotLoggedIn`].
    pub fn login_command(&self) -> String {
        self.kind.login_command(&self.host)
    }

    /// An existing pull request's address in the text, for
    /// [`Problem::AlreadyExists`].
    pub fn url(&self) -> Option<String> {
        find_url(&self.raw)
    }
}

impl fmt::Display for ForgeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.raw)
    }
}

impl std::error::Error for ForgeError {}

/// Recognizes what `gh` or `glab` complained about.
pub fn explain(text: &str) -> Problem {
    let t = text.to_lowercase();
    let has = |needles: &[&str]| needles.iter().any(|n| t.contains(n));
    if has(&[
        "executable file not found",
        "program not found",
        "cannot find the file",
        "no such file or directory (os error 2)",
        "el sistema no puede encontrar",
    ]) {
        Problem::NotInstalled
    } else if has(&["your own pull request"]) {
        Problem::OwnPr
    } else if has(&[
        "head branch was modified",
        "expected head sha",
        "sha does not match",
    ]) {
        Problem::HeadChanged
    } else if has(&[
        "not mergeable",
        "cannot be merged",
        "merge conflicts",
        "base branch policy",
        "is still a draft",
        "is in draft",
    ]) {
        Problem::NotMergeable
    } else if has(&[
        "already exists",
        "another open merge request already exists",
    ]) {
        Problem::AlreadyExists
    } else if has(&[
        "auth login",
        "not logged in",
        "not logged into",
        "authentication required",
        "bad credentials",
        "401",
        "unauthorized",
        "token is invalid",
        "token has expired",
        "no token",
        "has not been authenticated",
        "requires authentication",
    ]) {
        Problem::NotLoggedIn
    } else if has(&[
        "must first push",
        "push the branch",
        "head ref must be a branch",
        "head sha can't be blank",
        "source branch",
        "no commits between",
        "branch does not exist",
    ]) && !has(&["403"])
    {
        Problem::NotPushed
    } else if has(&[
        "403",
        "forbidden",
        "resource not accessible",
        "permission",
        "not allowed",
        "must have push access",
    ]) {
        Problem::NoPermission
    } else if has(&[
        "could not resolve to a",
        "404",
        "not found",
        "no pull requests found",
        "no merge request",
    ]) {
        Problem::NotFound
    } else if has(&[
        "could not resolve host",
        "no such host",
        "dial tcp",
        "connection refused",
        "connection reset",
        "timeout",
        "timed out",
        "network is unreachable",
        "error connecting to",
        "tls handshake",
        "eof",
    ]) {
        Problem::Network
    } else {
        Problem::Unknown
    }
}

/// The first web address in `text`.
fn find_url(text: &str) -> Option<String> {
    let start = text.find("https://").or_else(|| text.find("http://"))?;
    let url: String = text[start..]
        .chars()
        .take_while(|c| !c.is_whitespace() && !matches!(c, '"' | '\'' | '<' | '>' | ')'))
        .collect();
    Some(url.trim_end_matches(['.', ',']).to_string())
}

/// The number at the end of a pull request address (`.../pull/12`,
/// `.../-/merge_requests/7`).
fn number_in_url(url: &str) -> Option<u64> {
    url.trim_end_matches('/').rsplit('/').next()?.parse().ok()
}

/// A git remote: its name and address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitRemote {
    pub name: String,
    pub url: String,
}

/// The repository's remotes, `origin` first.
pub fn git_remotes(repo: &Path) -> Vec<GitRemote> {
    // Without running `git`: it is read each time a branch moves.
    let mut remotes = crate::read::remotes(repo).unwrap_or_default();
    remotes.sort_by_key(|r| r.name != "origin");
    remotes
}

/// The forge a host belongs to: the public ones by name, others when `gh`
/// or `glab` is logged in to them, and last by a hint in the name.
pub fn kind_of_host(host: &str, gh_hosts: &[String], glab_hosts: &[String]) -> Option<Kind> {
    let host = host.to_lowercase();
    if host == "github.com" {
        Some(Kind::GitHub)
    } else if host == "gitlab.com" {
        Some(Kind::GitLab)
    } else if gh_hosts.iter().any(|h| h.eq_ignore_ascii_case(&host)) {
        Some(Kind::GitHub)
    } else if glab_hosts.iter().any(|h| h.eq_ignore_ascii_case(&host)) || host.contains("gitlab") {
        Some(Kind::GitLab)
    } else if host.contains("github") {
        Some(Kind::GitHub)
    } else {
        None
    }
}

/// A host a tool knows and whether its login works there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostLogin {
    pub host: String,
    /// The active login.
    pub login: Option<String>,
    pub ok: bool,
    /// The other logins that work on this host (`gh` keeps several, one
    /// active at a time).
    pub others: Vec<String>,
}

/// What a tool says about itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolStatus {
    Missing,
    Installed(Vec<HostLogin>),
}

impl ToolStatus {
    fn hosts(&self) -> Vec<String> {
        match self {
            ToolStatus::Missing => Vec::new(),
            ToolStatus::Installed(h) => h.iter().map(|h| h.host.clone()).collect(),
        }
    }
}

/// Asks `gh` or `glab` which hosts it is logged in to. Never reads tokens.
pub fn tool_status(runner: &Runner, repo: &Path, kind: Kind) -> ToolStatus {
    match kind {
        Kind::GitHub => github::status(runner, repo),
        Kind::GitLab => gitlab::status(runner, repo),
    }
}

/// Finds the forge of a repository and checks its tool, using the runner
/// `RUMBO_FORGE_FAKE` asks for (the real tools otherwise).
pub fn detect(repo: &Path) -> Result<Forge, Unavailable> {
    detect_with(repo, &Runner::from_env())
}

/// [`detect`] with a chosen runner.
pub fn detect_with(repo: &Path, runner: &Runner) -> Result<Forge, Unavailable> {
    let remotes = git_remotes(repo);
    if remotes.is_empty() {
        return Err(Unavailable::NoRemote);
    }
    let parsed: Vec<(GitRemote, RemoteUrl)> = remotes
        .iter()
        .filter_map(|r| Some((r.clone(), parse_remote_url(&r.url)?)))
        .collect();
    // A known public host needs only its own tool.
    let mut gh: Option<ToolStatus> = None;
    let mut glab: Option<ToolStatus> = None;
    let simple = parsed
        .iter()
        .find(|(_, u)| kind_of_host(&u.host, &[], &[]).is_some());
    let needs_both = parsed.iter().any(|(_, u)| {
        let h = u.host.to_lowercase();
        h != "github.com" && h != "gitlab.com"
    });
    if needs_both {
        gh = Some(tool_status(runner, repo, Kind::GitHub));
        glab = Some(tool_status(runner, repo, Kind::GitLab));
    }
    let gh_hosts = gh.as_ref().map(ToolStatus::hosts).unwrap_or_default();
    let glab_hosts = glab.as_ref().map(ToolStatus::hosts).unwrap_or_default();
    let found = parsed
        .iter()
        .find_map(|(r, u)| Some((r, u, kind_of_host(&u.host, &gh_hosts, &glab_hosts)?)))
        .or_else(|| simple.map(|(r, u)| (r, u, kind_of_host(&u.host, &[], &[]).unwrap())));
    let Some((remote, url, kind)) = found else {
        let first = parsed
            .first()
            .map(|(_, u)| u.host.clone())
            .unwrap_or_else(|| remotes[0].url.clone());
        return Err(Unavailable::NotForge(first));
    };
    let status = match kind {
        Kind::GitHub => gh.unwrap_or_else(|| tool_status(runner, repo, kind)),
        Kind::GitLab => glab.unwrap_or_else(|| tool_status(runner, repo, kind)),
    };
    let host = url.host.clone();
    let ToolStatus::Installed(hosts) = status else {
        return Err(Unavailable::NotInstalled { kind, host });
    };
    let Some(login) = hosts
        .iter()
        .find(|h| h.ok && h.host.eq_ignore_ascii_case(&host))
    else {
        return Err(Unavailable::NotLoggedIn { kind, host });
    };
    Ok(Forge {
        kind,
        host,
        path: url.path.clone(),
        remote: remote.name.clone(),
        login: login.login.clone(),
        others: login.others.clone(),
        runner: runner.clone(),
    })
}

/// Makes `login` the tool's active account for the forge's host (`gh auth
/// switch`). This changes `gh` for every program, not just Rumbo, so the
/// caller asks first. GitHub only: `glab` keeps one account per host.
pub fn switch_account(forge: &Forge, login: &str) -> Result<(), ForgeError> {
    if forge.kind != Kind::GitHub {
        return Err(ForgeError::from_text(
            forge.kind,
            &forge.host,
            "unsupported",
        ));
    }
    let args: Vec<String> = ["auth", "switch", "--hostname", &forge.host, "--user", login]
        .map(String::from)
        .to_vec();
    let out = forge
        .runner
        .run(forge.kind, &std::env::temp_dir(), &args)
        .map_err(|e| ForgeError::new(forge, &e))?;
    if out.success {
        Ok(())
    } else {
        Err(ForgeError::new(forge, &out.combined()))
    }
}

/// Lists pull requests.
pub fn list(forge: &Forge, repo: &Path, filter: Filter) -> Result<Vec<PullRequest>, ForgeError> {
    match forge.kind {
        Kind::GitHub => github::list(forge, repo, filter),
        Kind::GitLab => gitlab::list(forge, repo, filter),
    }
}

/// Reads one pull request with its description, commits and file diffs.
pub fn view(forge: &Forge, repo: &Path, number: u64) -> Result<PrDetail, ForgeError> {
    match forge.kind {
        Kind::GitHub => github::view(forge, repo, number),
        Kind::GitLab => gitlab::view(forge, repo, number),
    }
}

/// Creates a pull request from a branch already on the remote.
pub fn create(forge: &Forge, repo: &Path, new: &NewPr) -> Result<Created, ForgeError> {
    let args = match forge.kind {
        Kind::GitHub => github::create_args(forge, new),
        Kind::GitLab => gitlab::create_args(forge, new),
    };
    let out = forge
        .runner
        .run(forge.kind, repo, &args)
        .map_err(|e| ForgeError::new(forge, &e))?;
    if !out.success {
        return Err(ForgeError::new(forge, &out.combined()));
    }
    let text = format!("{}\n{}", out.stdout, out.stderr);
    let url = find_url(&text).unwrap_or_default();
    Ok(Created {
        number: number_in_url(&url),
        url,
    })
}

/// Checks out a pull request's branch, like switching branches: git refuses
/// when uncommitted changes would be lost, and nothing is forced. Errors are
/// git's own words when git failed (see [`crate::problem`]).
pub fn checkout(forge: &Forge, repo: &Path, number: u64) -> Result<(), crate::Error> {
    let args = match forge.kind {
        Kind::GitHub => github::checkout_args(forge, number),
        Kind::GitLab => gitlab::checkout_args(forge, number),
    };
    let out = forge
        .runner
        .run(forge.kind, repo, &args)
        .map_err(crate::Error::Spawn)?;
    if out.success {
        Ok(())
    } else {
        Err(crate::Error::Git(out.combined()))
    }
}

/// The repository's default branch as git knows it locally
/// (`refs/remotes/<remote>/HEAD`), without asking the network.
pub fn default_branch(repo: &Path, remote: &str) -> Option<String> {
    let full = crate::write::run(
        repo,
        &[
            "symbolic-ref",
            "--quiet",
            "--short",
            &format!("refs/remotes/{remote}/HEAD"),
        ],
    )
    .ok()?;
    let full = full.trim();
    let name = full.strip_prefix(&format!("{remote}/")).unwrap_or(full);
    (!name.is_empty()).then(|| name.to_string())
}

/// Markdown without images, so showing a description never downloads
/// anything: `![alt](url)` becomes `alt` and `<img>` tags go away.
pub fn strip_images(markdown: &str) -> String {
    let mut out = String::with_capacity(markdown.len());
    let mut rest = markdown;
    loop {
        let md = rest.find("![");
        let html = find_ci(rest, "<img");
        let next = match (md, html) {
            (Some(a), Some(b)) => a.min(b),
            (Some(a), None) => a,
            (None, Some(b)) => b,
            (None, None) => break,
        };
        out.push_str(&rest[..next]);
        let tail = &rest[next..];
        if let Some(after_bang) = tail.strip_prefix("![") {
            // ![alt](url) or ![alt][ref]
            if let Some(close) = tail.find(']') {
                let alt = &tail[2..close];
                let after = &tail[close + 1..];
                let skip = if after.starts_with('(') {
                    after.find(')').map(|i| i + 1)
                } else if after.starts_with('[') {
                    after.find(']').map(|i| i + 1)
                } else {
                    Some(0)
                };
                if let Some(skip) = skip {
                    out.push_str(alt);
                    rest = &after[skip..];
                    continue;
                }
            }
            out.push_str("![");
            rest = after_bang;
        } else {
            match tail.find('>') {
                Some(end) => rest = &tail[end + 1..],
                None => {
                    rest = "";
                }
            }
        }
    }
    out.push_str(rest);
    out
}

fn find_ci(text: &str, needle: &str) -> Option<usize> {
    text.to_ascii_lowercase().find(needle)
}

/// A commit as the forge lists it, ready for the history views.
pub(crate) fn commit(id: String, subject: String, author: String, time: u64) -> Commit {
    Commit {
        id,
        parents: Vec::new(),
        subject,
        author,
        email: String::new(),
        time,
    }
}

/// The files of a diff, or why there are none.
pub(crate) fn files_of(diff: Result<String, ForgeError>) -> (Vec<PrFile>, Option<ForgeError>) {
    match diff {
        Ok(text) => (split_diff(&text), None),
        Err(e) => (Vec::new(), Some(e)),
    }
}

#[cfg(test)]
mod remote_tests {
    use super::git_remotes;

    #[test]
    fn remotes_are_read_as_written() {
        let repo = crate::test_repo::TempRepo::new("remotes");
        assert!(git_remotes(&repo.0).is_empty());
        for (name, url) in [
            ("a.b", "git@gitlab.com:x/y.git"),
            ("origin", "https://github.com/x/y.git"),
        ] {
            repo.git(&["remote", "add", name, url]);
        }
        repo.git(&[
            "config",
            "url.https://other/.insteadOf",
            "https://github.com/",
        ]);
        let got = git_remotes(&repo.0);
        let got: Vec<_> = got.iter().map(|r| (&*r.name, &*r.url)).collect();
        assert_eq!(
            got,
            [
                ("origin", "https://github.com/x/y.git"),
                ("a.b", "git@gitlab.com:x/y.git")
            ]
        );
    }
}
