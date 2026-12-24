//! The pull request tools: a short list or one in full, and changing them
//! (merge several in order, close, comment, approve, edit, run the checks
//! again). Everything that changes one is asked first, except what the person
//! set to automatic (see [`Plan::free`]).

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::Duration;

use rumbo_config::{AiStep, Settings};
use rumbo_core::forge::{
    self, Action, CheckResult, Checks, Filter, Forge, Local, MergeMethod, MergeState, PrDetail,
    PrState, PullRequest, Review, TalkKind,
};
use rumbo_core::{sync, write};
use serde_json::{Value, json};

use super::work::{automatic, is_main, short};

/// Characters of a description or a comment worth reading.
const MAX_TEXT: usize = 1_500;
/// The forge works out again whether a pull request can be merged after its
/// base changes: how many times to look, and how long between.
const LOOKS: usize = 15;
const BETWEEN: Duration = Duration::from_secs(2);

fn detect(root: &Path) -> Result<Forge, String> {
    forge::detect(root).map_err(|e| format!("Pull requests are not available: {e:?}"))
}

fn state(pr: &PullRequest) -> &'static str {
    match pr.state {
        PrState::Open if pr.draft => "draft",
        PrState::Open => "open",
        PrState::Closed => "closed",
        PrState::Merged => "merged",
    }
}

fn line(pr: &PullRequest) -> String {
    let checks = match pr.checks {
        Checks::None => "",
        Checks::Passing => ", checks passed",
        Checks::Failing => ", checks FAILED",
        Checks::Cancelled => ", checks cancelled",
        Checks::Pending => ", checks running",
    };
    let review = match pr.review {
        Review::Approved => ", approved",
        Review::ChangesRequested => ", changes requested",
        _ => "",
    };
    format!(
        "#{} {} -> {}, {}{checks}{review}: {}",
        pr.number,
        pr.head,
        pr.base,
        state(pr),
        pr.title
    )
}

fn clip(text: &str) -> String {
    let text = forge::strip_images(text.trim());
    match text.char_indices().nth(MAX_TEXT) {
        Some((i, _)) => format!("{}…", &text[..i]),
        None => text,
    }
}

/// The open ones, or one with its conversation and checks.
pub fn read(root: &Path, args: &Value) -> Result<String, String> {
    let forge = detect(root)?;
    let Some(number) = args["number"].as_u64() else {
        let list = forge::list(&forge, root, Filter::Open).map_err(short)?;
        if list.is_empty() {
            return Ok("No open pull requests.".into());
        }
        return Ok(list.iter().map(line).collect::<Vec<_>>().join("\n"));
    };
    let d = forge::view(&forge, root, number).map_err(short)?;
    let mut out = line(&d.pr);
    let merge = match d.merge {
        MergeState::Conflicts => "it has conflicts",
        MergeState::Blocked => "a rule of the repository is not met",
        MergeState::Behind => "its base has newer commits",
        MergeState::Ready | MergeState::Unknown => "",
    };
    if d.pr.state == PrState::Open && !merge.is_empty() {
        let _ = write!(out, "\nmerging: {merge}");
    }
    let _ = write!(
        out,
        "\n{} commits, {} files\n{}\n{}",
        d.commits.len(),
        d.files.len(),
        d.pr.url,
        clip(&d.body)
    );
    for t in &d.talk {
        let what = match &t.kind {
            TalkKind::Comment => String::new(),
            TalkKind::Approved => " approved".into(),
            TalkKind::ChangesRequested => " requested changes".into(),
            TalkKind::Reviewed => " reviewed".into(),
            TalkKind::Line { path, line } => match line {
                Some(line) => format!(" on {path}:{line}"),
                None => format!(" on {path}"),
            },
        };
        let _ = write!(out, "\n@{}{what}: {}", t.author, clip(&t.body));
    }
    for c in &d.checks {
        let result = match c.result {
            CheckResult::Passed | CheckResult::Skipped => continue,
            CheckResult::Failed => "failed",
            CheckResult::Cancelled => "cancelled",
            CheckResult::Running => "running",
        };
        let _ = write!(out, "\ncheck {} {result} {}", c.name, c.url);
    }
    Ok(out.trim_end().to_string())
}

/// What to do to each one.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Change {
    Merge(MergeMethod),
    DeleteBranch,
    Rerun(Vec<u64>),
    Do(Action),
}

struct One {
    detail: PrDetail,
    change: Change,
    /// Where a merge goes, once the ones before it are in.
    base: String,
}

pub struct Plan {
    root: PathBuf,
    forge: Forge,
    logins: Vec<String>,
    list: Vec<One>,
    delete: bool,
    verb: String,
}

/// Checks what was asked, before the person sees it.
pub fn plan(root: &Path, args: &Value, settings: &Settings) -> Result<Plan, String> {
    plan_in(root, detect(root)?, args, settings)
}

fn plan_in(root: &Path, forge: Forge, args: &Value, settings: &Settings) -> Result<Plan, String> {
    let numbers: Vec<u64> = match &args["numbers"] {
        Value::Array(l) => l.iter().filter_map(Value::as_u64).collect(),
        one => one.as_u64().into_iter().collect(),
    };
    if numbers.is_empty() {
        return Err("Pass `numbers`.".into());
    }
    let verb = args["action"].as_str().unwrap_or_default();
    let word = |key: &str| args[key].as_str().map(str::trim).unwrap_or_default();
    let text = word("text").to_string();
    let delete = args["delete_branch"]
        .as_bool()
        .unwrap_or(verb == "merge" || verb == "delete_branch");
    let method = match word("method") {
        "" => forge::merge_options(&forge, root).methods[0],
        "merge" => MergeMethod::Merge,
        "squash" => MergeMethod::Squash,
        "rebase" => MergeMethod::Rebase,
        _ => return Err("`method` is merge, squash or rebase.".into()),
    };
    let mut list: Vec<One> = Vec::new();
    for n in numbers {
        if list.iter().any(|o| o.detail.pr.number == n) {
            return Err(format!("#{n} is twice."));
        }
        let detail = forge::view(&forge, root, n).map_err(|e| format!("#{n}: {}", short(e)))?;
        let need = |state: PrState| match detail.pr.state == state {
            true => Ok(()),
            false => Err(format!("#{n} is {}.", self::state(&detail.pr))),
        };
        let mut base = detail.pr.base.clone();
        let change = match verb {
            "merge" => {
                need(PrState::Open)?;
                if detail.pr.draft {
                    return Err(format!("#{n} is a draft: mark it ready first."));
                }
                if detail.merge == MergeState::Conflicts {
                    return Err(format!("#{n} has conflicts with {base}."));
                }
                // On top of one merged before it: it goes where that went.
                if delete && let Some(under) = list.iter().find(|o| o.detail.pr.head == base) {
                    base = under.base.clone();
                }
                Change::Merge(method)
            }
            "delete_branch" => match detail.pr.state {
                PrState::Open => return Err(format!("#{n} is open.")),
                _ => Change::DeleteBranch,
            },
            "rerun" => {
                let bad = |r| matches!(r, CheckResult::Failed | CheckResult::Cancelled);
                let checks = detail.checks.iter().filter(|c| bad(c.result));
                let mut runs: Vec<u64> = checks.filter_map(|c| c.run).collect();
                runs.sort_unstable();
                runs.dedup();
                if runs.is_empty() {
                    return Err(format!("#{n} has no failed checks to run again."));
                }
                Change::Rerun(runs)
            }
            "comment" | "request_changes" if text.is_empty() => {
                return Err("Pass `text`.".into());
            }
            "comment" => Change::Do(Action::Comment(text.clone())),
            "approve" => Change::Do(Action::Approve(text.clone())),
            "request_changes" if !forge::can_request_changes(forge.kind) => {
                return Err("GitLab has no such review: comment instead.".into());
            }
            "request_changes" => Change::Do(Action::RequestChanges(text.clone())),
            "close" => {
                need(PrState::Open)?;
                Change::Do(Action::Close)
            }
            "reopen" => {
                need(PrState::Closed)?;
                Change::Do(Action::Reopen)
            }
            "ready" => Change::Do(Action::Ready),
            "draft" => Change::Do(Action::Draft),
            "retarget" => {
                base = word("base").to_string();
                if base.is_empty() || base == detail.pr.head {
                    return Err("Pass `base`, another branch.".into());
                }
                Change::Do(Action::Retarget(base.clone()))
            }
            "edit" => {
                let or = |new: &str, old: &str| match new.is_empty() {
                    true => old.to_string(),
                    false => new.to_string(),
                };
                let (title, body) = (word("title"), word("text"));
                if title.is_empty() && body.is_empty() {
                    return Err("Pass `title` or `text`.".into());
                }
                Change::Do(Action::Edit {
                    title: or(title, &detail.pr.title),
                    body: or(body, &detail.body),
                })
            }
            _ => return Err("Unknown `action`.".into()),
        };
        list.push(One {
            detail,
            change,
            base,
        });
    }
    Ok(Plan {
        root: root.to_path_buf(),
        forge,
        logins: settings.github_accounts.clone(),
        list,
        delete,
        verb: verb.to_string(),
    })
}

impl Plan {
    /// What the person approves, for the window.
    pub fn describe(&self) -> Value {
        let name = self.root.file_name().unwrap_or(self.root.as_os_str());
        let one = |o: &One| {
            let pr = &o.detail.pr;
            let text = match &o.change {
                Change::Do(Action::Comment(t) | Action::Approve(t) | Action::RequestChanges(t)) => {
                    t.clone()
                }
                Change::Do(Action::Edit { title, body }) => format!("{title}\n\n{body}"),
                _ => String::new(),
            };
            let method = match &o.change {
                Change::Merge(MergeMethod::Squash) => "squash",
                Change::Merge(MergeMethod::Rebase) => "rebase",
                _ => "",
            };
            let checks = match pr.checks {
                Checks::Failing => "failing",
                Checks::Cancelled => "cancelled",
                Checks::Pending => "pending",
                Checks::None | Checks::Passing => "",
            };
            let delete = self.delete
                && matches!(
                    o.change,
                    Change::Merge(_) | Change::DeleteBranch | Change::Do(Action::Close)
                )
                && forge::can_delete_branch(&self.root, &self.forge, &o.detail);
            json!({
                "number": pr.number,
                "title": pr.title,
                "action": self.verb,
                "base": o.base,
                "method": method,
                "text": text,
                "checks": if self.verb == "merge" { checks } else { "" },
                "delete": delete.then_some(&pr.head),
            })
        };
        json!({
            "repo": name.to_string_lossy(),
            "prs": self.list.iter().map(one).collect::<Vec<_>>(),
        })
    }

    /// The switch that lets this be done without asking; `None` for what is
    /// always asked: into the main branch, merging or approving one whose
    /// checks failed, merging one that someone asked to change, and deleting
    /// a branch that was not merged.
    fn step(&self, o: &One) -> Option<AiStep> {
        let pr = &o.detail.pr;
        let sound = !matches!(pr.checks, Checks::Failing | Checks::Cancelled);
        let (step, fine) = match &o.change {
            Change::Merge(_) => {
                let wanted = pr.review != Review::ChangesRequested;
                let fine = sound && wanted && !is_main(&self.root, &o.base);
                (AiStep::Merge, fine)
            }
            Change::DeleteBranch => (AiStep::Delete, pr.state == PrState::Merged),
            Change::Rerun(_) => (AiStep::Rerun, true),
            Change::Do(action) => match action {
                Action::Comment(_) => (AiStep::Comment, true),
                Action::Approve(_) => (AiStep::Review, sound),
                Action::RequestChanges(_) => (AiStep::Review, true),
                Action::Ready | Action::Draft | Action::Edit { .. } => (AiStep::Edit, true),
                Action::Retarget(base) => (AiStep::Edit, !is_main(&self.root, base)),
                Action::Close => (AiStep::Close, !self.delete),
                Action::Reopen => (AiStep::Close, true),
                Action::Merge { .. } => return None,
            },
        };
        fine.then_some(step)
    }

    /// Whether the person chose that all of this is done without asking.
    pub fn free(&self, settings: &Settings) -> bool {
        let on = automatic(&self.root, settings);
        let free = |o: &One| self.step(o).is_some_and(|s| on.contains(&s));
        self.list.iter().all(free)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Does it, in order; the first that fails stops the rest.
    pub fn run(&self, cancelled: impl Fn() -> bool) -> Result<String, String> {
        let mut done: Vec<String> = Vec::new();
        let before = sync::current_branch(&self.root);
        let mut result = Ok(());
        for one in &self.list {
            if cancelled() {
                result = Err("Cancelled.".to_string());
                break;
            }
            result = self
                .one(one, &mut done)
                .map_err(|e| format!("#{}: {e}", one.detail.pr.number));
            if result.is_err() {
                break;
            }
        }
        let merged = |o: &One| matches!(o.change, Change::Merge(_));
        if !done.is_empty() && self.list.iter().any(merged) {
            self.catch_up(before, &mut done);
        }
        let done = done.join("\n");
        match result {
            Ok(()) => Ok(done),
            Err(e) if done.is_empty() => Err(format!("{e}\nNothing was done.")),
            Err(e) => Err(format!("{e}\nAlready done, do not repeat it:\n{done}")),
        }
    }

    fn one(&self, one: &One, done: &mut Vec<String>) -> Result<(), String> {
        let n = one.detail.pr.number;
        match &one.change {
            Change::Merge(method) => return self.merge(one, *method, done),
            Change::DeleteBranch => {
                let merged = one.detail.pr.state == PrState::Merged;
                return self.delete_branch(&one.detail, merged, done);
            }
            Change::Rerun(runs) => {
                forge::rerun_failed(&self.forge, &self.root, runs).map_err(short)?
            }
            Change::Do(action) => forge::act(&self.forge, &self.root, n, action).map_err(short)?,
        }
        done.push(format!("#{n}: {} done", self.verb));
        if self.delete && one.change == Change::Do(Action::Close) {
            self.delete_branch(&one.detail, false, done)?;
        }
        Ok(())
    }

    fn merge(&self, one: &One, method: MergeMethod, done: &mut Vec<String>) -> Result<(), String> {
        let n = one.detail.pr.number;
        let mut now = one.detail.clone();
        for look in 0..LOOKS {
            now = forge::view(&self.forge, &self.root, n).map_err(short)?;
            if now.pr.base == one.base && now.merge != MergeState::Unknown {
                break;
            }
            // The last look decides, known or not.
            if look + 1 < LOOKS {
                std::thread::sleep(BETWEEN);
            }
        }
        if now.pr.state != PrState::Open || now.head_oid != one.detail.head_oid {
            return Err("it changed while the person decided: look at it again.".into());
        }
        if now.pr.base != one.base {
            return Err(format!("it goes into {}, not {}.", now.pr.base, one.base));
        }
        if now.merge == MergeState::Conflicts {
            return Err(format!("it has conflicts with {}.", now.pr.base));
        }
        let action = Action::Merge {
            method,
            head: now.head_oid.clone(),
        };
        let mut tries = 0;
        while let Err(e) = forge::act(&self.forge, &self.root, n, &action) {
            // The merge before this one is still settling in.
            tries += 1;
            if tries == 4 || !e.raw.to_lowercase().contains("base branch was modified") {
                return Err(short(e));
            }
            std::thread::sleep(BETWEEN);
        }
        if !forge::is_merged(&self.forge, &self.root, n).map_err(short)? {
            done.push(format!("#{n}: waiting in the merge queue of {}", one.base));
            return Err("it is in a queue: the ones after it have to wait.".into());
        }
        done.push(format!("#{n}: merged into {}", one.base));
        if self.delete && forge::can_delete_branch(&self.root, &self.forge, &now) {
            self.delete_branch(&now, true, done)?;
        }
        Ok(())
    }

    fn delete_branch(
        &self,
        detail: &PrDetail,
        merged: bool,
        done: &mut Vec<String>,
    ) -> Result<(), String> {
        let head = &detail.pr.head;
        let cleaned = forge::delete_branch(&self.forge, &self.root, &self.logins, detail, merged)
            .map_err(|e| format!("branch {head} not deleted: {e:?}"))?;
        let here = match cleaned.local {
            Local::Kept => ", still on this computer",
            Local::None | Local::Deleted => "",
        };
        done.push(format!("deleted branch: {head}{here}"));
        Ok(())
    }

    /// Brings the merges here. When deleting a branch left the person on
    /// its base, that one is brought up to date too.
    fn catch_up(&self, before: Option<String>, done: &mut Vec<String>) {
        let quiet = |_: &str| {};
        let now = sync::current_branch(&self.root);
        if now == before {
            let _ = sync::fetch(&self.root, &self.logins, &quiet);
            return;
        }
        let name = now.unwrap_or_default();
        let _ = sync::fetch(&self.root, &self.logins, &quiet);
        let forward = ["merge", "--ff-only", "--quiet", "@{upstream}"];
        done.push(match write::run(&self.root, &forward) {
            Ok(_) => format!("now on: {name}"),
            Err(_) => format!("now on: {name}, still to pull"),
        });
    }
}

#[cfg(test)]
#[path = "pulls_tests.rs"]
mod tests;
