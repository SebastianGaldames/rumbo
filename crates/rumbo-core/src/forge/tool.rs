//! Running `gh` and `glab`: without prompts, pagers, colors or update
//! checks, and with no console window. Or, for tests and screenshots, a
//! fake that answers from recorded files.
//!
//! # The fake (`RUMBO_FORGE_FAKE=<folder>`)
//!
//! The folder has a `gh` and/or a `glab` subfolder; a missing one means
//! "not installed". Inside:
//!
//! | Command | `gh/` | `glab/` |
//! | --- | --- | --- |
//! | auth status | `auth.json` (`gh auth status --json hosts`) | `auth.txt` (`glab auth status`) |
//! | list open | `pr-list.json` | `mr-list.json` |
//! | list mine | `pr-list-mine.json` | `mr-list-mine.json` |
//! | view N | `pr-view-N.json` | `mr-view-N.json` |
//! | diff N | `pr-diff-N.diff` | `mr-diff-N.diff` |
//! | commits of N | (in the view) | `mr-commits-N.json` |
//! | account lists | `api-user-repos.json`, `api-user-orgs.json`, `api-orgs-NAME-repos.json` | |
//! | switch account | rewrites `auth.json` | |
//!
//! `auth.json` may list several logins: `auth token --user LOGIN` answers a
//! made-up token for each, and calls run with that token read their answers
//! from `gh/users/LOGIN/` first (the same names as above).
//!
//! A missing auth file means "not logged in". Creating appends the
//! arguments to `created.log` and answers with a new address (or fails with
//! the text of `create-error.txt` when that file exists). Checking out
//! switches to the pull request's branch with the real `git` (creating it
//! from the current commit when it does not exist), so local safety checks
//! still apply. Nothing touches the network.
//!
//! What changes a pull request (comment, review, merge, close, edit...) is
//! appended to `actions.log` and, on GitHub, written into `pr-view-N.json`
//! and the lists, so it shows when read again; it fails with the text of
//! `action-error.txt` when that file exists. `pr-comments-N.json` has the
//! comments on lines and `repo-view.json` the ways to merge allowed.
//!
//! GitHub Actions: `run-list.json`, `run-view-ID.json` and, for a failed
//! job, `run-log-JOB.txt`. Running one again leaves it queued and cancelling
//! it, cancelled.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use super::Kind;
use crate::write::Output;

/// How `gh` and `glab` are reached.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Runner {
    /// The installed tools.
    Real,
    /// Recorded answers in a folder (see the module docs).
    Fake(PathBuf),
}

impl Runner {
    /// The fake when `RUMBO_FORGE_FAKE` names a folder, else the real tools.
    pub fn from_env() -> Self {
        match std::env::var_os("RUMBO_FORGE_FAKE") {
            Some(dir) if !dir.is_empty() => Runner::Fake(PathBuf::from(dir)),
            _ => Runner::Real,
        }
    }

    /// Runs the tool for `kind` in `repo`. `Err` holds why it could not
    /// start (not installed, for example).
    pub fn run(&self, kind: Kind, repo: &Path, args: &[String]) -> Result<Output, String> {
        self.run_with(kind, repo, args, None)
    }

    /// [`Self::run`] with a token for this one run (`GH_TOKEN`): to reach
    /// GitHub as a `gh` login that is not the active one. The token lives
    /// only in the child's environment.
    pub fn run_with(
        &self,
        kind: Kind,
        repo: &Path,
        args: &[String],
        token: Option<&str>,
    ) -> Result<Output, String> {
        match self {
            Runner::Real => real(kind, repo, args, token),
            Runner::Fake(dir) => fake(dir, kind, repo, args, token),
        }
    }
}

fn real(kind: Kind, repo: &Path, args: &[String], token: Option<&str>) -> Result<Output, String> {
    let tool = kind.tool();
    let mut cmd = Command::new(tool);
    if let Some(token) = token {
        cmd.env("GH_TOKEN", token);
    }
    cmd.args(args)
        .current_dir(repo)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        // Never wait for input nobody can see.
        .env("GH_PROMPT_DISABLED", "1")
        .env("NO_PROMPT", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        // No pagers, colors, spinners or update checks.
        .env("GH_PAGER", "")
        .env("GLAB_PAGER", "")
        .env("PAGER", "")
        .env("NO_COLOR", "1")
        .env("CLICOLOR", "0")
        .env("GH_SPINNER_DISABLED", "1")
        .env("GH_NO_UPDATE_NOTIFIER", "1")
        .env("GLAB_CHECK_UPDATE", "false")
        .env("GLAB_SEND_TELEMETRY", "false");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        // CREATE_NO_WINDOW: no console window flashing over the app.
        cmd.creation_flags(0x0800_0000);
    }
    let output = cmd.output().map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            format!("{tool}: executable file not found")
        } else {
            format!("{tool}: {e}")
        }
    })?;
    Ok(Output {
        success: output.status.success(),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    })
}

fn ok(stdout: String) -> Output {
    Output {
        success: true,
        stdout,
        stderr: String::new(),
    }
}

fn fail(stderr: &str) -> Output {
    Output {
        success: false,
        stdout: String::new(),
        stderr: stderr.to_string(),
    }
}

/// The value after `flag` in `args`.
fn flag<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
    let i = args.iter().position(|a| a == flag)?;
    args.get(i + 1).map(String::as_str)
}

/// What changes a pull request.
const ACTIONS: [&str; 10] = [
    "comment", "note", "review", "approve", "merge", "close", "reopen", "ready", "edit", "update",
];

fn log_action(base: &Path, args: &[String]) -> Result<(), String> {
    let log = base.join("actions.log");
    let before = std::fs::read_to_string(&log).unwrap_or_default();
    let line = serde_json::to_string(args).unwrap_or_default();
    std::fs::write(&log, format!("{before}{line}\n")).map_err(|e| e.to_string())
}

/// Leaves a run and its unfinished or failed jobs in another state.
fn change_run(base: &Path, id: &str, (status, conclusion): (&str, &str)) -> Result<(), String> {
    let set = |v: &mut serde_json::Value| {
        v["status"] = status.into();
        v["conclusion"] = conclusion.into();
    };
    for name in ["run-list.json".to_string(), format!("run-view-{id}.json")] {
        let path = base.join(name);
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        let mut all: serde_json::Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
        match all.as_array_mut() {
            Some(list) => list
                .iter_mut()
                .filter(|r| r["databaseId"].as_u64() == id.parse().ok())
                .for_each(set),
            None => {
                set(&mut all);
                let jobs = all["jobs"].as_array_mut().into_iter().flatten();
                jobs.filter(|j| j["conclusion"] != "success").for_each(set);
            }
        }
        std::fs::write(path, all.to_string()).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Writes what an action does into the recorded answers.
fn change(base: &Path, verb: &str, number: &str, args: &[String]) -> Result<(), String> {
    use serde_json::{Value, json};
    let has = |name: &str| args.iter().any(|a| a == name);
    let text = |name: &str| flag(args, name).unwrap_or_default().to_string();
    let load = |name: &str| -> Option<Value> {
        serde_json::from_str(&std::fs::read_to_string(base.join(name)).ok()?).ok()
    };
    let login = load("auth.json")
        .and_then(|v| {
            super::github::parse_status_json(&v.to_string())?
                .first()?
                .login
                .clone()
        })
        .unwrap_or_default();
    let now = "2026-12-20T12:00:00Z";
    let apply = |pr: &mut Value| {
        let mut push = |list: &str, item: Value| match pr[list].as_array_mut() {
            Some(l) => l.push(item),
            None => pr[list] = json!([item]),
        };
        match verb {
            "comment" => push(
                "comments",
                json!({ "author": { "login": login }, "body": text("--body"), "createdAt": now }),
            ),
            "review" => {
                let state = match has("--approve") {
                    true => "APPROVED",
                    false => "CHANGES_REQUESTED",
                };
                let review = json!({ "author": { "login": login }, "body": text("--body"),
                    "state": state, "submittedAt": now });
                push("reviews", review.clone());
                push("latestReviews", review);
                pr["reviewDecision"] = json!(state);
            }
            "merge" => pr["state"] = json!("MERGED"),
            "close" => pr["state"] = json!("CLOSED"),
            "reopen" => pr["state"] = json!("OPEN"),
            "ready" => pr["isDraft"] = json!(has("--undo")),
            "edit" => {
                for (name, key) in [
                    ("--title", "title"),
                    ("--body", "body"),
                    ("--base", "baseRefName"),
                ] {
                    if has(name) {
                        pr[key] = json!(text(name));
                    }
                }
            }
            _ => {}
        }
    };
    let save = |name: &str, v: &Value| {
        std::fs::write(base.join(name), v.to_string()).map_err(|e| e.to_string())
    };
    let view = format!("pr-view-{number}.json");
    if let Some(mut pr) = load(&view) {
        apply(&mut pr);
        save(&view, &pr)?;
    }
    for name in ["pr-list.json", "pr-list-mine.json"] {
        let Some(Value::Array(mut list)) = load(name) else {
            continue;
        };
        for pr in list
            .iter_mut()
            .filter(|p| p["number"].as_u64() == number.parse().ok())
        {
            apply(pr);
        }
        list.retain(|p| p["state"] == "OPEN");
        save(name, &Value::Array(list))?;
    }
    Ok(())
}

/// The token the fake hands out for a login (`gh auth token --user`).
const FAKE_TOKEN: &str = "fake-token-";

fn fake(
    dir: &Path,
    kind: Kind,
    repo: &Path,
    args: &[String],
    token: Option<&str>,
) -> Result<Output, String> {
    let tool = kind.tool();
    let base = dir.join(tool);
    if !base.is_dir() {
        return Err(format!("{tool}: executable file not found"));
    }
    // Run as another login: its answers live in `users/LOGIN/`, falling
    // back to the common ones.
    let user_dir = token
        .and_then(|t| t.strip_prefix(FAKE_TOKEN))
        .map(|login| base.join("users").join(login));
    let read = |name: &str| {
        user_dir
            .as_ref()
            .and_then(|d| std::fs::read_to_string(d.join(name)).ok())
            .or_else(|| std::fs::read_to_string(base.join(name)).ok())
    };
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    let number = args
        .iter()
        .skip(2)
        .find(|a| !a.is_empty() && a.chars().all(|c| c.is_ascii_digit()))
        .cloned()
        .unwrap_or_default();
    let (item, prefix) = match kind {
        Kind::GitHub => ("pr", "pr"),
        Kind::GitLab => ("mr", "mr"),
    };
    let out = match words.as_slice() {
        ["--version", ..] => ok(format!("{tool} version 0.0.0 (fake)\n")),
        ["auth", "status", ..] => match (kind, read("auth.json"), read("auth.txt")) {
            (Kind::GitHub, Some(json), _) => ok(json),
            (Kind::GitLab, _, Some(text)) => Output {
                success: true,
                stdout: String::new(),
                stderr: text,
            },
            (Kind::GitHub, None, _) => {
                fail("You are not logged into any GitHub hosts. To log in, run: gh auth login\n")
            }
            (Kind::GitLab, _, None) => {
                fail("No token found. Run glab auth login to authenticate.\n")
            }
        },
        // `gh auth token --hostname H --user LOGIN`: a made-up token for a
        // login `auth.json` lists.
        ["auth", "token", ..] if kind == Kind::GitHub => {
            let login = flag(args, "--user").unwrap_or_default();
            let known = read("auth.json").is_some_and(|json| {
                super::github::parse_status_json(&json).is_some_and(|hosts| {
                    hosts.iter().any(|h| {
                        h.login.as_deref() == Some(login) || h.others.iter().any(|o| o == login)
                    })
                })
            });
            if known && !login.is_empty() {
                ok(format!(
                    "{FAKE_TOKEN}{login}
"
                ))
            } else {
                fail(&format!(
                    "no oauth token found for github.com account {login}
"
                ))
            }
        }
        // `gh auth switch --hostname H --user LOGIN`: marks that login
        // active in `auth.json`.
        ["auth", "switch", ..] if kind == Kind::GitHub => {
            let login = flag(args, "--user").unwrap_or_default();
            let path = base.join("auth.json");
            let mut value: serde_json::Value = std::fs::read_to_string(&path)
                .ok()
                .and_then(|t| serde_json::from_str(&t).ok())
                .unwrap_or_default();
            let mut found = false;
            if let Some(hosts) = value.get_mut("hosts").and_then(|h| h.as_object_mut()) {
                for accounts in hosts.values_mut().filter_map(|a| a.as_array_mut()) {
                    if accounts.iter().any(|a| a["login"] == login) {
                        for a in accounts.iter_mut() {
                            let me = a["login"] == login;
                            found |= me;
                            a["active"] = serde_json::Value::Bool(me);
                        }
                    }
                }
            }
            if found {
                std::fs::write(&path, value.to_string()).map_err(|e| e.to_string())?;
                ok(format!(
                    "✓ Switched active account for github.com to {login}\n"
                ))
            } else {
                fail(&format!("not logged in to github.com account {login}\n"))
            }
        }
        [i, "list", ..] if *i == item => {
            let mine = args.iter().any(|a| a == "--author");
            let name = if mine {
                format!("{prefix}-list-mine.json")
            } else {
                format!("{prefix}-list.json")
            };
            ok(read(&name).unwrap_or_else(|| "[]".into()))
        }
        [i, "view", ..] if *i == item => match read(&format!("{prefix}-view-{number}.json")) {
            Some(json) => ok(json),
            None => fail(&format!(
                "GraphQL: Could not resolve to a PullRequest with the number of {number}.\n"
            )),
        },
        [i, "diff", ..] if *i == item => {
            ok(read(&format!("{prefix}-diff-{number}.diff")).unwrap_or_default())
        }
        // Creating a repository on GitHub: logged like `create`, answered
        // with the new repository (`orgs/ORG/repos` or `user/repos`).
        ["api", "--method", "POST", path, rest @ ..] if kind == Kind::GitHub => {
            if let Some(err) = read("create-error.txt") {
                return Ok(fail(&err));
            }
            let log = base.join("created.log");
            let before = std::fs::read_to_string(&log).unwrap_or_default();
            let line = serde_json::to_string(args).unwrap_or_default();
            std::fs::write(&log, format!("{before}{line}\n")).map_err(|e| e.to_string())?;
            let field = |key: &str| {
                rest.iter()
                    .find_map(|a| a.strip_prefix(&format!("{key}=")))
                    .unwrap_or_default()
                    .to_string()
            };
            let owner = path
                .strip_prefix("orgs/")
                .and_then(|p| p.split('/').next())
                .unwrap_or("octo");
            let name = field("name");
            ok(serde_json::json!({
                "full_name": format!("{owner}/{name}"),
                "name": name,
                "owner": {"login": owner},
                "private": field("private") == "true",
                "clone_url": format!("https://github.com/{owner}/{name}.git"),
            })
            .to_string())
        }
        // The GitHub account lists: `api-user-repos.json` for
        // `gh api --paginate user/repos?...` (the query is left out).
        ["api", "--paginate", path, ..] if kind == Kind::GitHub => {
            let name = path.split('?').next().unwrap_or_default().replace('/', "-");
            ok(read(&format!("api-{name}.json")).unwrap_or_else(|| "[]".into()))
        }
        ["api", path, ..] if kind == Kind::GitHub => {
            let n = path.split('/').rev().nth(1).unwrap_or_default();
            ok(read(&format!("pr-comments-{n}.json")).unwrap_or_else(|| "[]".into()))
        }
        ["api", path, ..] if path.contains("/notes") => {
            let n = path.split('/').rev().nth(1).unwrap_or_default();
            ok(read(&format!("mr-notes-{n}.json")).unwrap_or_else(|| "[]".into()))
        }
        ["repo", "view", ..] => ok(read("repo-view.json").unwrap_or_else(|| "{}".into())),
        ["run", "list", ..] => ok(read("run-list.json").unwrap_or_else(|| "[]".into())),
        ["run", "view", "--job", job, ..] => {
            ok(read(&format!("run-log-{job}.txt")).unwrap_or_default())
        }
        ["run", "view", id, ..] => match read(&format!("run-view-{id}.json")) {
            Some(json) => ok(json),
            None => fail("HTTP 404: Not Found"),
        },
        ["run", verb @ ("rerun" | "cancel"), id, ..] => {
            log_action(&base, args)?;
            let new = match *verb {
                "cancel" => ("completed", "cancelled"),
                _ => ("queued", ""),
            };
            change_run(&base, id, new)?;
            ok(String::new())
        }
        ["api", path, ..] => {
            let n = path.split('/').rev().nth(1).unwrap_or_default().to_string();
            ok(read(&format!("mr-commits-{n}.json")).unwrap_or_else(|| "[]".into()))
        }
        [i, "create", ..] if *i == item => {
            if let Some(err) = read("create-error.txt") {
                fail(&err)
            } else {
                let log = base.join("created.log");
                let before = std::fs::read_to_string(&log).unwrap_or_default();
                let count = before.lines().count() as u64;
                let line = serde_json::to_string(args).unwrap_or_default();
                std::fs::write(&log, format!("{before}{line}\n")).map_err(|e| e.to_string())?;
                let repo_arg = flag(args, "-R").unwrap_or("example/demo");
                let web = if repo_arg.starts_with("https://") {
                    repo_arg.to_string()
                } else if repo_arg.matches('/').count() >= 2 && kind == Kind::GitHub {
                    format!("https://{repo_arg}")
                } else {
                    let host = match kind {
                        Kind::GitHub => "github.com",
                        Kind::GitLab => "gitlab.com",
                    };
                    format!("https://{host}/{repo_arg}")
                };
                let n = 100 + count + 1;
                let url = match kind {
                    Kind::GitHub => format!("{web}/pull/{n}"),
                    Kind::GitLab => format!("{web}/-/merge_requests/{n}"),
                };
                ok(format!("{url}\n"))
            }
        }
        [i, "checkout", ..] if *i == item => {
            let view = read(&format!("{prefix}-view-{number}.json")).unwrap_or_default();
            let value: serde_json::Value = serde_json::from_str(&view).unwrap_or_default();
            let branch = value
                .get("headRefName")
                .or_else(|| value.get("source_branch"))
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string();
            if branch.is_empty() {
                fail(&format!("could not find pull request {number}\n"))
            } else {
                let exists = crate::write::run(
                    repo,
                    &[
                        "rev-parse",
                        "--verify",
                        "--quiet",
                        &format!("refs/heads/{branch}"),
                    ],
                )
                .is_ok();
                let result = if exists {
                    crate::write::switch_branch(repo, &branch)
                } else {
                    crate::write::run_en(repo, &["switch", "-c", &branch]).map(drop)
                };
                match result {
                    Ok(()) => ok(format!("Switched to branch '{branch}'\n")),
                    Err(e) => fail(&e.to_string()),
                }
            }
        }
        [i, verb, ..] if *i == item && ACTIONS.contains(verb) => {
            if let Some(err) = read("action-error.txt") {
                return Ok(fail(&err));
            }
            log_action(&base, args)?;
            if kind == Kind::GitHub {
                change(&base, verb, &number, args)?;
            }
            ok(String::new())
        }
        _ => fail(&format!(
            "fake {tool}: unknown command {}\n",
            args.join(" ")
        )),
    };
    Ok(out)
}
