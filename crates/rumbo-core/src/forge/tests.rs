use std::path::{Path, PathBuf};

use super::*;
use crate::ChangeKind;
use crate::test_repo::TempRepo;

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/forge")
}

fn fixture(name: &str) -> String {
    std::fs::read_to_string(fixtures().join(name)).unwrap()
}

fn forge(kind: Kind, host: &str, path: &str) -> Forge {
    Forge {
        kind,
        host: host.into(),
        path: path.into(),
        remote: "origin".into(),
        login: Some("someone".into()),
        others: Vec::new(),
        runner: Runner::Real,
    }
}

/// A copy of the fixtures, so the fake can write `created.log`.
fn fake_dir(name: &str, keep: &[&str]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "rumbo-forge-{name}-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    for tool in keep {
        let to = dir.join(tool);
        std::fs::create_dir_all(&to).unwrap();
        for entry in std::fs::read_dir(fixtures().join(tool)).unwrap() {
            let entry = entry.unwrap();
            std::fs::copy(entry.path(), to.join(entry.file_name())).unwrap();
        }
    }
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn repo_with_remote(name: &str, url: &str) -> TempRepo {
    let repo = TempRepo::new(name);
    repo.write("a.txt", "a\n");
    repo.commit("first");
    repo.git(&["remote", "add", "origin", url]);
    repo
}

// Remote addresses.

#[test]
fn remote_urls() {
    let cases = [
        (
            "https://github.com/example/demo.git",
            "github.com",
            "example/demo",
        ),
        (
            "https://github.com/example/demo",
            "github.com",
            "example/demo",
        ),
        (
            "https://user@GitHub.com/example/demo.git/",
            "github.com",
            "example/demo",
        ),
        (
            "git@github.com:example/demo.git",
            "github.com",
            "example/demo",
        ),
        (
            "ssh://git@github.com/example/demo.git",
            "github.com",
            "example/demo",
        ),
        (
            "ssh://git@ssh.github.com:443/example/demo.git",
            "github.com",
            "example/demo",
        ),
        (
            "ssh://git@gitlab.example.org:2222/group/sub/demo.git",
            "gitlab.example.org",
            "group/sub/demo",
        ),
        (
            "https://gitlab.com/group/sub/demo",
            "gitlab.com",
            "group/sub/demo",
        ),
        ("git@gitlab.com:group/demo.git", "gitlab.com", "group/demo"),
        (
            "https://ghe.example.com:8443/team/tool.git",
            "ghe.example.com",
            "team/tool",
        ),
    ];
    for (url, host, path) in cases {
        let parsed = parse_remote_url(url).unwrap_or_else(|| panic!("{url}"));
        assert_eq!(parsed.host, host, "{url}");
        assert_eq!(parsed.path, path, "{url}");
    }
    for url in [
        "C:\\repos\\demo",
        "C:/repos/demo",
        "/srv/git/demo.git",
        "../demo",
        "file:///srv/git/demo.git",
        "https://github.com/onlyone",
    ] {
        assert_eq!(parse_remote_url(url), None, "{url}");
    }
}

#[test]
fn hosts_to_forges() {
    let none: Vec<String> = Vec::new();
    assert_eq!(kind_of_host("github.com", &none, &none), Some(Kind::GitHub));
    assert_eq!(kind_of_host("GitLab.com", &none, &none), Some(Kind::GitLab));
    let gh = vec!["code.example.com".to_string()];
    let glab = vec!["git.example.org".to_string()];
    assert_eq!(
        kind_of_host("code.example.com", &gh, &glab),
        Some(Kind::GitHub)
    );
    assert_eq!(
        kind_of_host("git.example.org", &gh, &glab),
        Some(Kind::GitLab)
    );
    assert_eq!(
        kind_of_host("gitlab.example.net", &none, &none),
        Some(Kind::GitLab)
    );
    assert_eq!(kind_of_host("bitbucket.org", &gh, &glab), None);
}

#[test]
fn login_commands() {
    assert_eq!(Kind::GitHub.login_command("github.com"), "gh auth login");
    assert_eq!(
        Kind::GitHub.login_command("ghe.example.com"),
        "gh auth login --hostname ghe.example.com"
    );
    assert_eq!(Kind::GitLab.login_command("gitlab.com"), "glab auth login");
}

// Tool status.

#[test]
fn gh_status_json_and_text() {
    let hosts = github::parse_status_json(&fixture("gh/auth.json")).unwrap();
    assert_eq!(hosts.len(), 1);
    assert_eq!(hosts[0].host, "github.com");
    assert_eq!(hosts[0].login.as_deref(), Some("octo-dev"));
    assert!(hosts[0].ok);
    assert!(hosts[0].others.is_empty());

    // Several logins: the active one, and the others that work.
    let hosts = github::parse_status_json(&fixture("gh/auth-two-accounts.json")).unwrap();
    assert_eq!(hosts[0].login.as_deref(), Some("octo-dev"));
    assert_eq!(hosts[0].others, ["octo-work"]);
    let text = "github.com\n  ✓ Logged in to github.com account octo-dev (keyring)\n  - Active account: true\n  ✓ Logged in to github.com account octo-work (keyring)\n  - Active account: false\n";
    let hosts = github::parse_status_text(text);
    assert_eq!(hosts[0].login.as_deref(), Some("octo-dev"));
    assert_eq!(hosts[0].others, ["octo-work"]);

    let text = "github.com\n  ✓ Logged in to github.com account octo-dev (keyring)\n  - Active account: true\n  - Token: gho_************************************\nghe.example.com\n  X Failed to log in to ghe.example.com account someone (default)\n";
    let hosts = github::parse_status_text(text);
    assert_eq!(hosts.len(), 2);
    assert_eq!(hosts[0].login.as_deref(), Some("octo-dev"));
    assert!(hosts[0].ok);
    assert_eq!(hosts[1].host, "ghe.example.com");
    assert!(!hosts[1].ok);
    // The old wording.
    let hosts = github::parse_status_text(
        "github.com\n  ✓ Logged in to github.com as old-user (oauth_token)\n",
    );
    assert_eq!(hosts[0].login.as_deref(), Some("old-user"));
}

#[test]
fn glab_status_text() {
    let hosts = github::parse_status_text(&fixture("glab/auth.txt"));
    assert_eq!(hosts.len(), 2);
    assert_eq!(hosts[0].host, "gitlab.com");
    assert_eq!(hosts[0].login.as_deref(), Some("ana-dev"));
    assert!(hosts[0].ok);
    assert_eq!(hosts[1].host, "gitlab.example.org");
    assert!(!hosts[1].ok);
}

// Reading JSON.

#[test]
fn gh_list_is_read() {
    let prs = github::parse_list(&fixture("gh/pr-list.json")).unwrap();
    assert_eq!(prs.len(), 4);
    let p = &prs[0];
    assert_eq!(p.number, 42);
    assert_eq!(p.title, "Dark mode for the graph and panels");
    assert_eq!(p.author, "octo-dev");
    assert_eq!(p.state, PrState::Open);
    assert!(!p.draft);
    assert_eq!(
        (p.head.as_str(), p.base.as_str()),
        ("feature/dark-mode", "main")
    );
    assert_eq!(p.review, Review::Approved);
    assert_eq!(p.checks, Checks::Passing);
    assert_eq!(p.created, parse_time("2026-12-14T09:12:40Z").unwrap());
    assert_eq!(p.url, "https://github.com/example/demo/pull/42");
    assert_eq!(prs[1].review, Review::ChangesRequested);
    assert_eq!(prs[1].checks, Checks::Failing);
    assert!(prs[2].draft);
    assert_eq!(prs[2].checks, Checks::Pending);
    assert_eq!(prs[2].review, Review::None);
    assert_eq!(prs[3].checks, Checks::None);
    assert_eq!(prs[3].review, Review::Required);
    assert_eq!(prs[3].author, "app/dependabot");
}

#[test]
fn gh_view_is_read() {
    let (pr, body, commits) = github::parse_view(&fixture("gh/pr-view-42.json")).unwrap();
    assert_eq!(pr.number, 42);
    assert_eq!(pr.approvals, Some(1));
    assert!(body.starts_with("Adds a dark palette"));
    assert_eq!(commits.len(), 3);
    assert_eq!(commits[0].subject, "Add theme tokens");
    assert_eq!(commits[0].author, "Octo Dev");
    assert_eq!(commits[2].time, parse_time("2026-12-16T09:50:00Z").unwrap());
}

#[test]
fn glab_list_and_view_are_read() {
    let mrs = gitlab::parse_list(&fixture("glab/mr-list.json")).unwrap();
    assert_eq!(mrs.len(), 2);
    let m = &mrs[0];
    assert_eq!(m.number, 7);
    assert!(m.draft);
    assert_eq!(m.author, "ana-dev");
    assert_eq!(m.head, "feature/search-author");
    assert_eq!(m.checks, Checks::Pending);
    assert_eq!(m.updated, parse_time("2026-12-16T11:30:15Z").unwrap());
    assert_eq!(mrs[1].checks, Checks::Failing);
    assert_eq!(mrs[1].review, Review::Required);

    let (mr, body) = gitlab::parse_view(&fixture("glab/mr-view-6.json")).unwrap();
    assert_eq!(mr.number, 6);
    assert_eq!(mr.approvals, Some(0));
    assert!(body.contains("empty history"));
    let commits = gitlab::parse_commits(&fixture("glab/mr-commits-6.json"));
    assert_eq!(commits.len(), 2);
    assert_eq!(commits[0].subject, "Check for an empty history");
    assert_eq!(commits[1].author, "Pablo M.");
}

#[test]
fn checks_rollup() {
    use serde_json::json;
    let c = |v: serde_json::Value| github::checks_of(Some(&v));
    assert_eq!(c(json!([])), Checks::None);
    assert_eq!(github::checks_of(None), Checks::None);
    assert_eq!(c(json!([{"state": "PENDING"}])), Checks::Pending);
    assert_eq!(
        c(json!([{"status": "COMPLETED", "conclusion": "SKIPPED"}, {"state": "SUCCESS"}])),
        Checks::Passing
    );
    assert_eq!(
        c(json!([{"status": "QUEUED", "conclusion": ""}, {"state": "ERROR"}])),
        Checks::Failing
    );
}

#[test]
fn bad_json_is_an_error() {
    assert!(github::parse_list("not json").is_err());
    assert!(gitlab::parse_view("{}").is_err());
}

// Times.

#[test]
fn times() {
    assert_eq!(parse_time("1970-01-01T00:00:00Z"), Some(0));
    assert_eq!(parse_time("2000-03-01T00:00:00Z"), Some(951_868_800));
    assert_eq!(parse_time("2026-12-16T10:05:02Z"), Some(1_797_415_502));
    assert_eq!(
        parse_time("2026-12-16T12:05:02.123+02:00"),
        parse_time("2026-12-16T10:05:02Z")
    );
    assert_eq!(
        parse_time("2026-12-16T05:05:02-0500"),
        parse_time("2026-12-16T10:05:02Z")
    );
    assert_eq!(parse_time(""), None);
    assert_eq!(parse_time("yesterday"), None);
}

// Diffs.

#[test]
fn whole_diff_is_split_into_files() {
    let files = split_diff(&fixture("gh/pr-diff-42.diff"));
    let summary: Vec<(&str, ChangeKind, usize, usize)> = files
        .iter()
        .map(|f| (f.change.path.as_str(), f.change.kind, f.added, f.removed))
        .collect();
    assert_eq!(
        summary,
        vec![
            ("src/theme.rs", ChangeKind::Modified, 10, 2),
            ("src/system.rs", ChangeKind::Added, 6, 0),
            ("docs/old-colors.md", ChangeKind::Deleted, 0, 3),
            ("assets/icon-dark.png", ChangeKind::Added, 0, 0),
        ]
    );
    assert_eq!(files[3].diff, crate::FileDiff::Binary);
    let crate::FileDiff::Text(lines) = &files[0].diff else {
        panic!("text expected");
    };
    // Line numbers continue across blocks.
    assert_eq!(lines[0].old, Some(1));
    assert!(lines.iter().any(|l| l.new == Some(28)));

    let files = split_diff(&fixture("gh/pr-diff-41.diff"));
    assert_eq!(files[1].change.kind, ChangeKind::Renamed);
    assert_eq!(files[1].change.path, "src/auth.rs");
    assert_eq!(files[1].change.old_path.as_deref(), Some("src/app.rs"));
    assert!(split_diff("").is_empty());
}

#[test]
fn images_are_dropped_from_descriptions() {
    assert_eq!(
        strip_images("Before ![shot](https://example.com/a.png) after"),
        "Before shot after"
    );
    assert_eq!(
        strip_images("x <img src=\"https://example.com/a.png\" width=200> y"),
        "x  y"
    );
    assert_eq!(
        strip_images("a [link](https://e.com) b"),
        "a [link](https://e.com) b"
    );
    assert_eq!(strip_images("odd ![ text"), "odd ![ text");
}

// Errors.

#[test]
fn errors_are_recognized() {
    assert_eq!(
        explain("To get started with GitHub CLI, please run:  gh auth login"),
        Problem::NotLoggedIn
    );
    assert_eq!(explain("HTTP 401: Bad credentials"), Problem::NotLoggedIn);
    assert_eq!(
        explain("error connecting to api.github.com\ncheck your internet connection"),
        Problem::Network
    );
    assert_eq!(
        explain("GraphQL: Resource not accessible by integration (createPullRequest)"),
        Problem::NoPermission
    );
    assert_eq!(
        explain("GraphQL: Could not resolve to a PullRequest with the number of 99."),
        Problem::NotFound
    );
    assert_eq!(
        explain(
            "a pull request for branch \"x\" into branch \"main\" already exists:\nhttps://github.com/example/demo/pull/5"
        ),
        Problem::AlreadyExists
    );
    assert_eq!(
        explain("gh: executable file not found"),
        Problem::NotInstalled
    );
    assert_eq!(explain("something odd"), Problem::Unknown);
    let e = ForgeError::from_text(
        Kind::GitHub,
        "github.com",
        "a pull request for branch \"x\" into branch \"main\" already exists:\nhttps://github.com/example/demo/pull/5\n",
    );
    assert_eq!(
        e.url().as_deref(),
        Some("https://github.com/example/demo/pull/5")
    );
    assert_eq!(
        number_in_url("https://gitlab.com/g/r/-/merge_requests/12"),
        Some(12)
    );
}

// Command lines.

#[test]
fn gh_command_lines() {
    let f = forge(Kind::GitHub, "github.com", "example/demo");
    let args = github::list_args(&f, Filter::Open);
    assert_eq!(
        &args[..6],
        ["pr", "list", "-R", "example/demo", "--state", "open"]
    );
    assert!(args.contains(&"--json".to_string()));
    assert!(!args.contains(&"--author".to_string()));
    let args = github::list_args(&f, Filter::Mine);
    assert!(args.ends_with(&["--author".to_string(), "@me".to_string()]));
    assert_eq!(
        github::diff_args(&f, 7),
        ["pr", "diff", "7", "-R", "example/demo", "--color", "never"]
    );
    assert_eq!(
        github::checkout_args(&f, 7),
        ["pr", "checkout", "7", "-R", "example/demo"]
    );
    let new = NewPr {
        title: "Add \"quotes\"; and $vars".into(),
        body: "line 1\nline 2".into(),
        head: "feature/x".into(),
        base: "main".into(),
        draft: true,
    };
    assert_eq!(
        github::create_args(&f, &new),
        [
            "pr",
            "create",
            "-R",
            "example/demo",
            "--title",
            "Add \"quotes\"; and $vars",
            "--body",
            "line 1\nline 2",
            "--base",
            "main",
            "--head",
            "feature/x",
            "--draft"
        ]
    );
    let ghe = forge(Kind::GitHub, "ghe.example.com", "team/tool");
    assert_eq!(ghe.repo_arg(), "ghe.example.com/team/tool");
}

#[test]
fn glab_command_lines() {
    let f = forge(Kind::GitLab, "gitlab.com", "group/sub/demo");
    assert_eq!(f.repo_arg(), "group/sub/demo");
    let args = gitlab::list_args(&f, Filter::Mine);
    assert_eq!(
        &args[..6],
        ["mr", "list", "-R", "group/sub/demo", "-F", "json"]
    );
    assert!(args.ends_with(&["--author".to_string(), "someone".to_string()]));
    assert_eq!(
        gitlab::commits_args(&f, 6),
        [
            "api",
            "projects/group%2Fsub%2Fdemo/merge_requests/6/commits",
            "--hostname",
            "gitlab.com"
        ]
    );
    let new = NewPr {
        title: "T".into(),
        body: String::new(),
        head: "fix/a".into(),
        base: "main".into(),
        draft: false,
    };
    let args = gitlab::create_args(&f, &new);
    assert!(args.contains(&"--yes".to_string()));
    assert!(args.contains(&"--no-editor".to_string()));
    assert!(!args.contains(&"--draft".to_string()));
    let own = forge(Kind::GitLab, "gitlab.example.org", "team/tool");
    assert_eq!(own.repo_arg(), "https://gitlab.example.org/team/tool");
}

// The whole path through the fake.

#[test]
fn detect_through_the_fake() {
    let fake = fake_dir("detect", &["gh"]);
    let runner = Runner::Fake(fake.clone());

    let repo = TempRepo::new("forge-no-remote");
    assert_eq!(detect_with(&repo.0, &runner), Err(Unavailable::NoRemote));

    let repo = repo_with_remote("forge-local", "/srv/git/demo.git");
    assert!(matches!(
        detect_with(&repo.0, &runner),
        Err(Unavailable::NotForge(_))
    ));

    let repo = repo_with_remote("forge-gh", "https://github.com/example/demo.git");
    let forge = detect_with(&repo.0, &runner).unwrap();
    assert_eq!(forge.kind, Kind::GitHub);
    assert_eq!(forge.path, "example/demo");
    assert_eq!(forge.login.as_deref(), Some("octo-dev"));

    assert!(forge.others.is_empty());

    // Two logins in gh: switching the active one.
    std::fs::copy(
        fake.join("gh/auth-two-accounts.json"),
        fake.join("gh/auth.json"),
    )
    .unwrap();
    let forge = detect_with(&repo.0, &runner).unwrap();
    assert_eq!(forge.login.as_deref(), Some("octo-dev"));
    assert_eq!(forge.others, ["octo-work"]);
    switch_account(&forge, "octo-work").unwrap();
    let forge = detect_with(&repo.0, &runner).unwrap();
    assert_eq!(forge.login.as_deref(), Some("octo-work"));
    assert_eq!(forge.others, ["octo-dev"]);
    assert!(switch_account(&forge, "nobody").is_err());

    // glab is not installed in this fake.
    let repo = repo_with_remote("forge-gl", "git@gitlab.com:group/demo.git");
    assert_eq!(
        detect_with(&repo.0, &runner),
        Err(Unavailable::NotInstalled {
            kind: Kind::GitLab,
            host: "gitlab.com".into()
        })
    );

    // Logged out.
    std::fs::remove_file(fake.join("gh/auth.json")).unwrap();
    let repo = repo_with_remote("forge-gh2", "https://github.com/example/demo.git");
    assert_eq!(
        detect_with(&repo.0, &runner),
        Err(Unavailable::NotLoggedIn {
            kind: Kind::GitHub,
            host: "github.com".into()
        })
    );
    let _ = std::fs::remove_dir_all(fake);
}

#[test]
fn list_view_create_and_checkout_through_the_fake() {
    let fake = fake_dir("flow", &["gh", "glab"]);
    let runner = Runner::Fake(fake.clone());
    let repo = repo_with_remote("forge-flow", "https://github.com/example/demo.git");
    let forge = detect_with(&repo.0, &runner).unwrap();

    assert_eq!(list(&forge, &repo.0, Filter::Open).unwrap().len(), 4);
    assert_eq!(list(&forge, &repo.0, Filter::Mine).unwrap().len(), 1);
    let detail = view(&forge, &repo.0, 42).unwrap();
    assert_eq!(detail.commits.len(), 3);
    assert_eq!(detail.files.len(), 4);
    assert!(detail.diff_error.is_none());
    let err = view(&forge, &repo.0, 99).unwrap_err();
    assert_eq!(err.problem, Problem::NotFound);

    let created = create(
        &forge,
        &repo.0,
        &NewPr {
            title: "New".into(),
            body: "Body".into(),
            head: "feature/x".into(),
            base: "main".into(),
            draft: false,
        },
    )
    .unwrap();
    assert_eq!(created.number, Some(101));
    assert_eq!(created.url, "https://github.com/example/demo/pull/101");
    let log = std::fs::read_to_string(fake.join("gh/created.log")).unwrap();
    assert!(log.contains("\"--title\",\"New\""));

    std::fs::write(
        fake.join("gh/create-error.txt"),
        "a pull request for branch \"feature/x\" into branch \"main\" already exists:\nhttps://github.com/example/demo/pull/101\n",
    )
    .unwrap();
    let err = create(
        &forge,
        &repo.0,
        &NewPr {
            title: "Again".into(),
            body: String::new(),
            head: "feature/x".into(),
            base: "main".into(),
            draft: false,
        },
    )
    .unwrap_err();
    assert_eq!(err.problem, Problem::AlreadyExists);

    // Checking out switches to the branch, and refuses to lose changes.
    checkout(&forge, &repo.0, 42).unwrap();
    assert_eq!(
        crate::sync::current_branch(&repo.0).as_deref(),
        Some("feature/dark-mode")
    );
    repo.git(&["switch", "--quiet", "main"]);
    repo.git(&["switch", "--quiet", "-c", "feature/login"]);
    repo.write("a.txt", "committed on login\n");
    repo.commit("login change");
    repo.git(&["switch", "--quiet", "main"]);
    repo.write("a.txt", "uncommitted\n");
    let err = checkout(&forge, &repo.0, 41).unwrap_err();
    assert!(matches!(
        crate::problem::of(&err),
        crate::problem::Problem::LocalChanges(_)
    ));
    assert_eq!(repo.read("a.txt"), "uncommitted\n");

    // GitLab through the same fake.
    let gl = repo_with_remote("forge-flow-gl", "git@gitlab.com:example/group/demo.git");
    let forge = detect_with(&gl.0, &runner).unwrap();
    assert_eq!(forge.kind, Kind::GitLab);
    assert_eq!(forge.login.as_deref(), Some("ana-dev"));
    assert_eq!(list(&forge, &gl.0, Filter::Open).unwrap().len(), 2);
    let detail = view(&forge, &gl.0, 6).unwrap();
    assert_eq!(detail.commits.len(), 2);
    assert_eq!(detail.files.len(), 1);
    let created = create(
        &forge,
        &gl.0,
        &NewPr {
            title: "MR".into(),
            body: String::new(),
            head: "fix/a".into(),
            base: "main".into(),
            draft: true,
        },
    )
    .unwrap();
    assert_eq!(
        created.url,
        "https://gitlab.com/example/group/demo/-/merge_requests/101"
    );
    let _ = std::fs::remove_dir_all(fake);
}

#[test]
fn default_branch_is_read_locally() {
    let remote = TempRepo::bare("forge-default-remote");
    let seed = TempRepo::clone_of("forge-default-seed", &remote);
    seed.write("a.txt", "a\n");
    seed.commit("first");
    seed.git(&["push", "--quiet", "origin", "main"]);
    let clone = TempRepo::clone_of("forge-default-clone", &remote);
    assert_eq!(default_branch(&clone.0, "origin").as_deref(), Some("main"));
    assert_eq!(default_branch(&clone.0, "nope"), None);
}
