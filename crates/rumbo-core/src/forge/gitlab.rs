//! GitLab through `glab`: command lines and reading its JSON. GitLab calls
//! pull requests "merge requests"; the models are the same.

use std::path::Path;

use serde_json::Value;

use super::github::{parse_status_text, str_of};
use super::{
    Checks, Filter, Forge, ForgeError, Kind, NewPr, PrDetail, PrState, PullRequest, Review, Runner,
    ToolStatus, commit, files_of, parse_time,
};

fn s(v: &[&str]) -> Vec<String> {
    v.iter().map(|a| a.to_string()).collect()
}

pub(crate) fn list_args(forge: &Forge, filter: Filter) -> Vec<String> {
    let mut args = s(&[
        "mr",
        "list",
        "-R",
        &forge.repo_arg(),
        "-F",
        "json",
        "--per-page",
        "100",
    ]);
    if filter == Filter::Mine {
        let me = forge.login.clone().unwrap_or_else(|| "@me".into());
        args.extend(["--author".to_string(), me]);
    }
    args
}

pub(crate) fn view_args(forge: &Forge, number: u64) -> Vec<String> {
    s(&[
        "mr",
        "view",
        &number.to_string(),
        "-R",
        &forge.repo_arg(),
        "-F",
        "json",
    ])
}

pub(crate) fn diff_args(forge: &Forge, number: u64) -> Vec<String> {
    s(&[
        "mr",
        "diff",
        &number.to_string(),
        "-R",
        &forge.repo_arg(),
        "--color",
        "never",
    ])
}

/// Percent-encodes a project path for the API (`group/repo` ->
/// `group%2Frepo`).
pub(crate) fn encode_path(path: &str) -> String {
    let mut out = String::new();
    for b in path.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

pub(crate) fn commits_args(forge: &Forge, number: u64) -> Vec<String> {
    s(&[
        "api",
        &format!(
            "projects/{}/merge_requests/{number}/commits",
            encode_path(&forge.path)
        ),
        "--hostname",
        &forge.host,
    ])
}

pub(crate) fn create_args(forge: &Forge, new: &NewPr) -> Vec<String> {
    let mut args = s(&[
        "mr",
        "create",
        "-R",
        &forge.repo_arg(),
        "--title",
        &new.title,
        "--description",
        &new.body,
        "--source-branch",
        &new.head,
        "--target-branch",
        &new.base,
        "--yes",
        "--no-editor",
    ]);
    if new.draft {
        args.push("--draft".into());
    }
    args
}

pub(crate) fn checkout_args(forge: &Forge, number: u64) -> Vec<String> {
    s(&[
        "mr",
        "checkout",
        &number.to_string(),
        "-R",
        &forge.repo_arg(),
    ])
}

/// Which hosts `glab` is logged in to (it writes this on standard error).
pub(crate) fn status(runner: &Runner, repo: &Path) -> ToolStatus {
    match runner.run(Kind::GitLab, repo, &s(&["auth", "status"])) {
        Ok(out) => ToolStatus::Installed(parse_status_text(&format!(
            "{}\n{}",
            out.stdout, out.stderr
        ))),
        Err(_) => ToolStatus::Missing,
    }
}

fn time_of(v: &Value, key: &str) -> u64 {
    parse_time(&str_of(v, key)).unwrap_or(0)
}

/// The pipeline's status as checks.
pub(crate) fn checks_of(v: &Value) -> Checks {
    let status = v
        .get("head_pipeline")
        .filter(|p| !p.is_null())
        .or_else(|| v.get("pipeline").filter(|p| !p.is_null()))
        .map(|p| str_of(p, "status"))
        .unwrap_or_default();
    match status.as_str() {
        "success" => Checks::Passing,
        "failed" | "canceled" | "canceling" => Checks::Failing,
        "running"
        | "pending"
        | "created"
        | "waiting_for_resource"
        | "preparing"
        | "scheduled"
        | "manual"
        | "waiting_for_callback" => Checks::Pending,
        _ => Checks::None,
    }
}

/// One merge request from `glab`'s JSON.
pub(crate) fn parse_mr(v: &Value) -> Option<PullRequest> {
    let number = v.get("iid")?.as_u64()?;
    let state = match str_of(v, "state").as_str() {
        "merged" => PrState::Merged,
        "closed" | "locked" => PrState::Closed,
        _ => PrState::Open,
    };
    let title = str_of(v, "title");
    let draft = v.get("draft").and_then(Value::as_bool).unwrap_or(false)
        || v.get("work_in_progress")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        || title.starts_with("Draft:");
    let merge_status = str_of(v, "detailed_merge_status");
    let approved = v.get("approved").and_then(Value::as_bool);
    let review = match (merge_status.as_str(), approved) {
        ("not_approved", _) | (_, Some(false)) => Review::Required,
        (_, Some(true)) => Review::Approved,
        _ => Review::None,
    };
    let approvals = v.get("approved_by").and_then(Value::as_array).map(Vec::len);
    Some(PullRequest {
        number,
        title,
        author: v
            .get("author")
            .map(|a| str_of(a, "username"))
            .unwrap_or_default(),
        state,
        draft,
        head: str_of(v, "source_branch"),
        base: str_of(v, "target_branch"),
        created: time_of(v, "created_at"),
        updated: time_of(v, "updated_at"),
        review,
        approvals,
        checks: checks_of(v),
        url: str_of(v, "web_url"),
    })
}

pub(crate) fn parse_list(text: &str) -> Result<Vec<PullRequest>, String> {
    let value: Value = serde_json::from_str(text.trim()).map_err(|e| e.to_string())?;
    Ok(value
        .as_array()
        .map(|a| a.iter().filter_map(parse_mr).collect())
        .unwrap_or_default())
}

pub(crate) fn parse_view(text: &str) -> Result<(PullRequest, String), String> {
    let v: Value = serde_json::from_str(text.trim()).map_err(|e| e.to_string())?;
    let pr = parse_mr(&v).ok_or("missing merge request number")?;
    Ok((pr, str_of(&v, "description")))
}

/// Commits from the API, oldest first.
pub(crate) fn parse_commits(text: &str) -> Vec<crate::Commit> {
    let value: Value = serde_json::from_str(text.trim()).unwrap_or_default();
    let mut commits: Vec<crate::Commit> = value
        .as_array()
        .map(|a| {
            a.iter()
                .map(|c| {
                    let time = parse_time(&str_of(c, "authored_date"))
                        .or_else(|| parse_time(&str_of(c, "created_at")))
                        .unwrap_or(0);
                    commit(
                        str_of(c, "id"),
                        str_of(c, "title"),
                        str_of(c, "author_name"),
                        time,
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    // The API lists newest first.
    commits.reverse();
    commits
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
    let text = run_ok(forge, repo, &view_args(forge, number))?;
    let (pr, body) = parse_view(&text).map_err(|e| ForgeError::new(forge, &e))?;
    let commits = run_ok(forge, repo, &commits_args(forge, number))
        .map(|t| parse_commits(&t))
        .unwrap_or_default();
    let (files, diff_error) = files_of(run_ok(forge, repo, &diff_args(forge, number)));
    Ok(PrDetail {
        pr,
        body,
        commits,
        files,
        diff_error,
    })
}
