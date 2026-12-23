//! GitHub through `gh`: command lines and reading its JSON.

use std::path::Path;

use serde_json::Value;

use super::{
    Check, CheckResult, Checks, Filter, Forge, ForgeError, HostLogin, Kind, MergeState, NewPr,
    PrDetail, PrState, PullRequest, Review, Runner, Talk, TalkKind, ToolStatus, commit, files_of,
    parse_time,
};

/// Fields read for each pull request in the list.
pub(crate) const LIST_FIELDS: &str = "number,title,author,state,isDraft,headRefName,baseRefName,createdAt,updatedAt,reviewDecision,statusCheckRollup,url";
/// Extra fields read for one pull request.
pub(crate) const VIEW_FIELDS: &str = "number,title,author,state,isDraft,headRefName,baseRefName,createdAt,updatedAt,reviewDecision,statusCheckRollup,url,body,commits,latestReviews,reviews,comments,mergeable,mergeStateStatus,headRefOid,isCrossRepository";

fn s(v: &[&str]) -> Vec<String> {
    v.iter().map(|a| a.to_string()).collect()
}

pub(crate) fn list_args(forge: &Forge, filter: Filter) -> Vec<String> {
    let repo = forge.repo_arg();
    let mut args = s(&[
        "pr",
        "list",
        "-R",
        &repo,
        "--state",
        "open",
        "--limit",
        "100",
        "--json",
        LIST_FIELDS,
    ]);
    if filter == Filter::Mine {
        args.extend(s(&["--author", "@me"]));
    }
    args
}

pub(crate) fn view_args(forge: &Forge, number: u64) -> Vec<String> {
    s(&[
        "pr",
        "view",
        &number.to_string(),
        "-R",
        &forge.repo_arg(),
        "--json",
        VIEW_FIELDS,
    ])
}

pub(crate) fn diff_args(forge: &Forge, number: u64) -> Vec<String> {
    s(&[
        "pr",
        "diff",
        &number.to_string(),
        "-R",
        &forge.repo_arg(),
        "--color",
        "never",
    ])
}

/// The comments on lines of files, which `gh pr view` leaves out.
pub(crate) fn line_comments_args(forge: &Forge, number: u64) -> Vec<String> {
    s(&[
        "api",
        &format!("repos/{}/pulls/{number}/comments?per_page=100", forge.path),
        "--hostname",
        &forge.host,
    ])
}

pub(crate) fn create_args(forge: &Forge, new: &NewPr) -> Vec<String> {
    let mut args = s(&[
        "pr",
        "create",
        "-R",
        &forge.repo_arg(),
        "--title",
        &new.title,
        "--body",
        &new.body,
        "--base",
        &new.base,
        "--head",
        &new.head,
    ]);
    if new.draft {
        args.push("--draft".into());
    }
    args
}

pub(crate) fn checkout_args(forge: &Forge, number: u64) -> Vec<String> {
    s(&[
        "pr",
        "checkout",
        &number.to_string(),
        "-R",
        &forge.repo_arg(),
    ])
}

/// Which hosts `gh` is logged in to.
pub(crate) fn status(runner: &Runner, repo: &Path) -> ToolStatus {
    let Ok(out) = runner.run(
        Kind::GitHub,
        repo,
        &s(&["auth", "status", "--json", "hosts"]),
    ) else {
        return ToolStatus::Missing;
    };
    if let Some(hosts) = parse_status_json(&out.stdout) {
        return ToolStatus::Installed(hosts);
    }
    // Older `gh` without `--json`: read the text.
    match runner.run(Kind::GitHub, repo, &s(&["auth", "status"])) {
        Ok(out) => ToolStatus::Installed(parse_status_text(&format!(
            "{}\n{}",
            out.stdout, out.stderr
        ))),
        Err(_) => ToolStatus::Missing,
    }
}

/// Reads `gh auth status --json hosts`.
pub(crate) fn parse_status_json(text: &str) -> Option<Vec<HostLogin>> {
    let value: Value = serde_json::from_str(text.trim()).ok()?;
    let hosts = value.get("hosts")?.as_object()?;
    Some(
        hosts
            .iter()
            .map(|(host, accounts)| {
                let accounts = accounts.as_array().cloned().unwrap_or_default();
                let active = accounts
                    .iter()
                    .find(|a| a.get("active").and_then(Value::as_bool) == Some(true))
                    .or(accounts.first());
                let ok = active.is_some_and(|a| str_of(a, "state") == "success");
                let login = active.map(|a| str_of(a, "login")).filter(|l| !l.is_empty());
                let mut others: Vec<String> = Vec::new();
                for a in &accounts {
                    let l = str_of(a, "login");
                    if str_of(a, "state") == "success"
                        && !l.is_empty()
                        && Some(&l) != login.as_ref()
                        && !others.contains(&l)
                    {
                        others.push(l);
                    }
                }
                HostLogin {
                    host: host.to_lowercase(),
                    login,
                    ok,
                    others,
                }
            })
            .collect(),
    )
}

/// Reads the text of `gh auth status`.
pub(crate) fn parse_status_text(text: &str) -> Vec<HostLogin> {
    let mut hosts: Vec<HostLogin> = Vec::new();
    for line in text.lines() {
        if line.trim().is_empty() {
            continue;
        }
        if !line.starts_with(char::is_whitespace) && !line.trim().contains(' ') {
            hosts.push(HostLogin {
                host: line.trim().trim_end_matches(':').to_lowercase(),
                login: None,
                ok: false,
                others: Vec::new(),
            });
            continue;
        }
        let Some(current) = hosts.last_mut() else {
            continue;
        };
        if let Some(i) = line.find("Logged in to ") {
            let rest = &line[i + "Logged in to ".len()..];
            let login = rest
                .split_once(" account ")
                .or_else(|| rest.split_once(" as "))
                .map(|(_, l)| l.split_whitespace().next().unwrap_or_default().to_string());
            let login = login.filter(|l| !l.is_empty());
            if current.login.is_none() {
                current.login = login;
                current.ok = true;
            } else if let Some(l) = login
                && Some(&l) != current.login.as_ref()
                && !current.others.contains(&l)
            {
                current.others.push(l);
            }
        }
    }
    hosts
}

pub(crate) fn str_of(v: &Value, key: &str) -> String {
    v.get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

pub(crate) fn time_of(v: &Value, key: &str) -> u64 {
    parse_time(&str_of(v, key)).unwrap_or(0)
}

/// The overall result of `statusCheckRollup`.
pub(crate) fn checks_of(rollup: Option<&Value>) -> Checks {
    let Some(items) = rollup.and_then(Value::as_array) else {
        return Checks::None;
    };
    let mut any = false;
    let mut pending = false;
    let mut cancelled = false;
    for item in items {
        any = true;
        let state = str_of(item, "state").to_uppercase();
        let status = str_of(item, "status").to_uppercase();
        let conclusion = str_of(item, "conclusion").to_uppercase();
        if !state.is_empty() {
            match state.as_str() {
                "FAILURE" | "ERROR" => return Checks::Failing,
                "PENDING" | "EXPECTED" => pending = true,
                _ => {}
            }
            continue;
        }
        if status != "COMPLETED" && !status.is_empty() {
            pending = true;
            continue;
        }
        match conclusion.as_str() {
            "FAILURE" | "TIMED_OUT" | "ACTION_REQUIRED" | "STARTUP_FAILURE" => {
                return Checks::Failing;
            }
            "CANCELLED" => cancelled = true,
            "" => pending = true,
            _ => {}
        }
    }
    match (any, pending) {
        (false, _) => Checks::None,
        (true, true) => Checks::Pending,
        (true, false) if cancelled => Checks::Cancelled,
        (true, false) => Checks::Passing,
    }
}

/// Each check of `statusCheckRollup`.
pub(crate) fn parse_checks(rollup: &Value) -> Vec<Check> {
    let items = rollup.as_array().into_iter().flatten();
    items
        .map(|c| {
            // A status of another service, or a check run.
            let old = c.get("context").is_some();
            let (name, url) = match old {
                true => (str_of(c, "context"), str_of(c, "targetUrl")),
                false => (str_of(c, "name"), str_of(c, "detailsUrl")),
            };
            let end = match old {
                true => str_of(c, "state"),
                false if str_of(c, "status") == "COMPLETED" => str_of(c, "conclusion"),
                false => String::new(),
            };
            let result = match end.as_str() {
                "SUCCESS" => CheckResult::Passed,
                "SKIPPED" | "NEUTRAL" => CheckResult::Skipped,
                "CANCELLED" | "STALE" => CheckResult::Cancelled,
                "" | "PENDING" | "EXPECTED" => CheckResult::Running,
                _ => CheckResult::Failed,
            };
            let run = url
                .split_once("/actions/runs/")
                .and_then(|(_, r)| r.split('/').next()?.parse().ok());
            Check {
                name,
                group: str_of(c, "workflowName"),
                result,
                url,
                run,
            }
        })
        .collect()
}

/// Comments and reviews of `gh pr view --json`, oldest first.
pub(crate) fn parse_talk(v: &Value, lines: &Value) -> Vec<Talk> {
    let list = |v: &Value| v.as_array().cloned().unwrap_or_default();
    let who = |c: &Value, key: &str| c.get(key).map(|a| str_of(a, "login")).unwrap_or_default();
    let mut talk: Vec<Talk> = Vec::new();
    for c in list(&v["comments"]) {
        talk.push(Talk {
            author: who(&c, "author"),
            time: time_of(&c, "createdAt"),
            body: str_of(&c, "body"),
            kind: TalkKind::Comment,
        });
    }
    for r in list(&v["reviews"]) {
        let body = str_of(&r, "body");
        let kind = match str_of(&r, "state").as_str() {
            "APPROVED" => TalkKind::Approved,
            "CHANGES_REQUESTED" => TalkKind::ChangesRequested,
            // Not sent yet, or only a wrapper of comments on lines.
            "PENDING" => continue,
            _ if body.trim().is_empty() => continue,
            _ => TalkKind::Reviewed,
        };
        talk.push(Talk {
            author: who(&r, "author"),
            time: time_of(&r, "submittedAt"),
            body,
            kind,
        });
    }
    for c in list(lines) {
        talk.push(Talk {
            author: who(&c, "user"),
            time: time_of(&c, "created_at"),
            body: str_of(&c, "body"),
            kind: TalkKind::Line {
                path: str_of(&c, "path"),
                line: c["line"].as_u64().or(c["original_line"].as_u64()),
            },
        });
    }
    talk.sort_by_key(|t| t.time);
    talk
}

/// One pull request from `gh`'s JSON.
pub(crate) fn parse_pr(v: &Value) -> Option<PullRequest> {
    let number = v.get("number")?.as_u64()?;
    let state = match str_of(v, "state").to_uppercase().as_str() {
        "MERGED" => PrState::Merged,
        "CLOSED" => PrState::Closed,
        _ => PrState::Open,
    };
    let review = match str_of(v, "reviewDecision").to_uppercase().as_str() {
        "APPROVED" => Review::Approved,
        "CHANGES_REQUESTED" => Review::ChangesRequested,
        "REVIEW_REQUIRED" => Review::Required,
        _ => Review::None,
    };
    let approvals = v.get("latestReviews").and_then(Value::as_array).map(|r| {
        r.iter()
            .filter(|r| str_of(r, "state").eq_ignore_ascii_case("APPROVED"))
            .count()
    });
    Some(PullRequest {
        number,
        title: str_of(v, "title"),
        author: v
            .get("author")
            .map(|a| str_of(a, "login"))
            .unwrap_or_default(),
        state,
        draft: v.get("isDraft").and_then(Value::as_bool).unwrap_or(false),
        head: str_of(v, "headRefName"),
        base: str_of(v, "baseRefName"),
        created: time_of(v, "createdAt"),
        updated: time_of(v, "updatedAt"),
        review,
        approvals,
        checks: checks_of(v.get("statusCheckRollup")),
        url: str_of(v, "url"),
    })
}

/// The list from `gh pr list --json`.
pub(crate) fn parse_list(text: &str) -> Result<Vec<PullRequest>, String> {
    let value: Value = serde_json::from_str(text.trim()).map_err(|e| e.to_string())?;
    Ok(value
        .as_array()
        .map(|a| a.iter().filter_map(parse_pr).collect())
        .unwrap_or_default())
}

/// The pull request, description and commits from `gh pr view --json`.
pub(crate) fn parse_view(text: &str) -> Result<(PullRequest, String, Vec<crate::Commit>), String> {
    let v: Value = serde_json::from_str(text.trim()).map_err(|e| e.to_string())?;
    let pr = parse_pr(&v).ok_or("missing pull request number")?;
    let commits = v
        .get("commits")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .map(|c| {
                    let author = c
                        .get("authors")
                        .and_then(Value::as_array)
                        .and_then(|a| a.first())
                        .map(|a| {
                            let name = str_of(a, "name");
                            if name.is_empty() {
                                str_of(a, "login")
                            } else {
                                name
                            }
                        })
                        .unwrap_or_default();
                    let time = parse_time(&str_of(c, "authoredDate"))
                        .or_else(|| parse_time(&str_of(c, "committedDate")))
                        .unwrap_or(0);
                    commit(str_of(c, "oid"), str_of(c, "messageHeadline"), author, time)
                })
                .collect()
        })
        .unwrap_or_default();
    Ok((pr, str_of(&v, "body"), commits))
}

fn run_ok(forge: &Forge, repo: &Path, args: &[String]) -> Result<String, ForgeError> {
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

pub(crate) fn list(
    forge: &Forge,
    repo: &Path,
    filter: Filter,
) -> Result<Vec<PullRequest>, ForgeError> {
    let text = run_ok(forge, repo, &list_args(forge, filter))?;
    parse_list(&text).map_err(|e| ForgeError::new(forge, &e))
}

pub(crate) fn view(forge: &Forge, repo: &Path, number: u64) -> Result<PrDetail, ForgeError> {
    // At the same time: each is a trip to GitHub.
    let (text, diff, lines) = std::thread::scope(|s| {
        let diff = s.spawn(|| run_ok(forge, repo, &diff_args(forge, number)));
        let lines = s.spawn(|| run_ok(forge, repo, &line_comments_args(forge, number)));
        let text = run_ok(forge, repo, &view_args(forge, number));
        let gone = || Err(ForgeError::new(forge, "gh stopped"));
        (
            text,
            diff.join().unwrap_or_else(|_| gone()),
            lines.join().unwrap_or_else(|_| gone()),
        )
    });
    let text = text?;
    let (pr, body, commits) = parse_view(&text).map_err(|e| ForgeError::new(forge, &e))?;
    let v: Value = serde_json::from_str(text.trim()).unwrap_or_default();
    // Without them the rest is still worth showing.
    let lines: Value = lines
        .ok()
        .and_then(|t| serde_json::from_str(t.trim()).ok())
        .unwrap_or_default();
    let (files, diff_error) = files_of(diff);
    Ok(PrDetail {
        pr,
        body,
        talk: parse_talk(&v, &lines),
        checks: parse_checks(&v["statusCheckRollup"]),
        merge: MergeState::of_github(&str_of(&v, "mergeable"), &str_of(&v, "mergeStateStatus")),
        head_oid: str_of(&v, "headRefOid"),
        cross: v["isCrossRepository"] == true,
        commits,
        files,
        diff_error,
    })
}
