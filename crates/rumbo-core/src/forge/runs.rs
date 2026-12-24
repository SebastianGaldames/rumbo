//! GitHub Actions: what ran and is running in the repository, one run with
//! its jobs and steps, why a job failed, and running again or stopping one.
//! Only through `gh`, like the pull requests.

use std::path::Path;

use serde_json::Value;

use super::act::run;
use super::github::{str_of, time_of};
use super::{Forge, ForgeError};

/// How many runs the list has.
const LIMIT: &str = "100";
/// Lines of a failed job's log worth reading.
const LOG_LINES: usize = 60;

/// How a run, a job or a step is going.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunState {
    /// Waiting for a computer, or for someone's approval.
    Queued,
    Running,
    Passed,
    Failed,
    Cancelled,
    Skipped,
}

impl RunState {
    /// Not finished yet.
    pub fn active(self) -> bool {
        matches!(self, Self::Queued | Self::Running)
    }

    fn of(v: &Value) -> Self {
        match str_of(v, "status").as_str() {
            "completed" => match str_of(v, "conclusion").as_str() {
                "success" => Self::Passed,
                "cancelled" => Self::Cancelled,
                "skipped" | "neutral" | "stale" => Self::Skipped,
                _ => Self::Failed,
            },
            "in_progress" => Self::Running,
            _ => Self::Queued,
        }
    }
}

/// One run of a workflow.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Run {
    pub id: u64,
    pub workflow: String,
    pub title: String,
    /// The branch or tag it ran for.
    pub branch: String,
    pub commit: String,
    /// What started it: `push`, `pull_request`…
    pub event: String,
    pub state: RunState,
    pub started: u64,
    /// The last change; the end, once finished.
    pub updated: u64,
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    pub name: String,
    pub state: RunState,
    pub started: u64,
    pub ended: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Job {
    pub id: u64,
    pub name: String,
    pub state: RunState,
    pub started: u64,
    pub ended: u64,
    pub url: String,
    pub steps: Vec<Step>,
}

const FIELDS: &str = "databaseId,workflowName,displayTitle,headBranch,headSha,event,status,conclusion,startedAt,updatedAt,url";

fn parse_run(v: &Value) -> Option<Run> {
    Some(Run {
        id: v["databaseId"].as_u64()?,
        workflow: str_of(v, "workflowName"),
        title: str_of(v, "displayTitle"),
        branch: str_of(v, "headBranch"),
        commit: str_of(v, "headSha"),
        event: str_of(v, "event"),
        state: RunState::of(v),
        started: time_of(v, "startedAt"),
        updated: time_of(v, "updatedAt"),
        url: str_of(v, "url"),
    })
}

fn parse_job(v: &Value) -> Option<Job> {
    let steps = v["steps"].as_array().into_iter().flatten();
    Some(Job {
        id: v["databaseId"].as_u64()?,
        name: str_of(v, "name"),
        state: RunState::of(v),
        started: time_of(v, "startedAt"),
        ended: time_of(v, "completedAt"),
        url: str_of(v, "url"),
        steps: steps
            .map(|s| Step {
                name: str_of(s, "name"),
                state: RunState::of(s),
                started: time_of(s, "startedAt"),
                ended: time_of(s, "completedAt"),
            })
            .collect(),
    })
}

fn gh(forge: &Forge, repo: &Path, args: &[&str]) -> Result<String, ForgeError> {
    let place = forge.repo_arg();
    let args = args.iter().copied().chain(["-R", &place]);
    let args: Vec<String> = args.map(String::from).collect();
    run(forge, repo, &args)
}

fn json(forge: &Forge, text: &str) -> Result<Value, ForgeError> {
    serde_json::from_str(text).map_err(|e| ForgeError::new(forge, &e.to_string()))
}

/// The latest runs, newest first.
pub fn runs(forge: &Forge, repo: &Path) -> Result<Vec<Run>, ForgeError> {
    let args = ["run", "list", "--limit", LIMIT, "--json", FIELDS];
    let list = json(forge, &gh(forge, repo, &args)?)?;
    let list = list.as_array().into_iter().flatten();
    Ok(list.filter_map(parse_run).collect())
}

/// One run as it is now, with its jobs.
pub fn run_detail(forge: &Forge, repo: &Path, id: u64) -> Result<(Run, Vec<Job>), ForgeError> {
    let fields = format!("{FIELDS},jobs");
    let args = ["run", "view", &id.to_string(), "--json", &fields];
    let v = json(forge, &gh(forge, repo, &args)?)?;
    let run = parse_run(&v).ok_or_else(|| ForgeError::new(forge, "unexpected answer"))?;
    let jobs = v["jobs"].as_array().into_iter().flatten();
    Ok((run, jobs.filter_map(parse_job).collect()))
}

/// Runs it again: only what did not pass, or all of it.
pub fn rerun(forge: &Forge, repo: &Path, id: u64, all: bool) -> Result<(), ForgeError> {
    let id = id.to_string();
    let args = ["run", "rerun", &id, "--failed"];
    gh(forge, repo, &args[..if all { 3 } else { 4 }]).map(drop)
}

pub fn cancel_run(forge: &Forge, repo: &Path, id: u64) -> Result<(), ForgeError> {
    gh(forge, repo, &["run", "cancel", &id.to_string()]).map(drop)
}

/// The end of what a failed job wrote, up to its last error. `None` while
/// its run is not over: GitHub gives it only then.
pub fn failed_log(forge: &Forge, repo: &Path, job: u64) -> Result<Option<String>, ForgeError> {
    let job = job.to_string();
    match gh(forge, repo, &["run", "view", "--job", &job, "--log-failed"]) {
        Ok(text) => Ok(Some(shorten(&text))),
        Err(e) if e.raw.contains("still in progress") => Ok(None),
        Err(e) => Err(e),
    }
}

/// Without the job, the step and the time each line starts with, nor the
/// colors and marks of the log.
fn shorten(log: &str) -> String {
    let mut lines: Vec<String> = Vec::new();
    let mut last_error = None;
    for line in log.lines() {
        let line = line.splitn(3, '\t').last().unwrap_or_default();
        let line = line.trim_start_matches('\u{feff}');
        let line = match line.split_once(' ') {
            Some((time, rest)) if time.ends_with('Z') && time.contains('T') => rest,
            _ => line,
        };
        let line = without_colors(line);
        let line = line.trim_end();
        if line.starts_with("##[endgroup]") {
            continue;
        }
        if line.starts_with("##[error]") {
            last_error = Some(lines.len());
        }
        let line = line.trim_start_matches("##[error]");
        lines.push(line.trim_start_matches("##[group]").to_string());
    }
    let end = last_error.map_or(lines.len(), |i| i + 1);
    lines[end.saturating_sub(LOG_LINES)..end].join("\n")
}

/// Drops the terminal's color codes.
fn without_colors(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        if c != '\u{1b}' {
            out.push(c);
        } else if chars.next() == Some('[') {
            // Up to the letter that ends the code.
            for c in chars.by_ref() {
                if c.is_ascii_alphabetic() {
                    break;
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::forge::{Kind, Runner};
    use std::path::PathBuf;

    fn forge(name: &str) -> (PathBuf, Forge) {
        let dir = std::env::temp_dir().join(format!("rumbo-runs-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("gh")).unwrap();
        let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/forge/gh");
        for f in std::fs::read_dir(from).unwrap().flatten() {
            std::fs::copy(f.path(), dir.join("gh").join(f.file_name())).unwrap();
        }
        let forge = Forge {
            kind: Kind::GitHub,
            host: "github.com".into(),
            path: "example/demo".into(),
            remote: "origin".into(),
            login: None,
            others: Vec::new(),
            runner: Runner::Fake(dir.clone()),
        };
        (dir, forge)
    }

    #[test]
    fn reads_runs_jobs_and_why_one_failed() {
        let (dir, forge) = forge("read");
        let list = runs(&forge, &dir).unwrap();
        let states: Vec<RunState> = list.iter().map(|r| r.state).collect();
        use RunState::*;
        assert_eq!(states, [Running, Queued, Failed, Cancelled, Passed]);
        assert_eq!(
            (list[0].workflow.as_str(), list[0].branch.as_str()),
            ("Release", "v1.2.0")
        );
        let (run, jobs) = run_detail(&forge, &dir, list[2].id).unwrap();
        assert_eq!(run, list[2]);
        assert_eq!(jobs[0].state, Failed);
        assert_eq!(jobs[0].ended - jobs[0].started, 95);
        assert_eq!(jobs[0].steps.last().unwrap().state, Skipped);
        let log = failed_log(&forge, &dir, jobs[0].id).unwrap().unwrap();
        assert!(log.starts_with("Run cargo test"), "{log}");
        assert!(
            log.ends_with("Process completed with exit code 101."),
            "{log}"
        );
        assert!(!log.contains('\u{1b}') && !log.contains("##["), "{log}");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn runs_again_and_cancels() {
        let (dir, forge) = forge("act");
        let state = |i: usize| runs(&forge, &dir).unwrap()[i].state;
        let list = runs(&forge, &dir).unwrap();
        rerun(&forge, &dir, list[2].id, false).unwrap();
        assert_eq!(state(2), RunState::Queued);
        cancel_run(&forge, &dir, list[0].id).unwrap();
        assert_eq!(state(0), RunState::Cancelled);
        let log = std::fs::read_to_string(dir.join("gh/actions.log")).unwrap();
        assert!(log.contains("--failed") && log.contains("cancel"), "{log}");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn keeps_the_end_of_a_long_log() {
        let long: String = (0..200)
            .map(|i| format!("a\tb\t2026-01-01T00:00:00Z line {i}\n"))
            .collect();
        let short = shorten(&long);
        assert_eq!(short.lines().count(), LOG_LINES);
        assert!(short.ends_with("line 199"));
    }
}
