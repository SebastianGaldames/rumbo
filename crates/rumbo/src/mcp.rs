//! `rumbo --mcp`: Rumbo as a set of tools for the AI a person already uses
//! (Claude Code, Codex), over the Model Context Protocol. Rumbo has no AI of
//! its own and sends nothing to one: it answers the program that started it,
//! through its standard input and output, one JSON message per line.
//!
//! The answers are short on purpose: the AI reads them again on every step.
//! Whatever writes is first shown to the person in a window (`approve`) and
//! done only if they approve it. The steps the person set to automatic are
//! done at once (`Plan::free`) and shown afterwards (`notice`), or in the
//! window that asks for the rest.

pub mod approve;
pub mod notice;
mod pulls;
pub mod work;

use std::io::{BufRead as _, Read as _, Write as _};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard, mpsc};

use rumbo_config::{AiStep, Settings};
use serde_json::{Value, json};

/// Protocol versions this server speaks, the newest first.
const VERSIONS: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];

/// The argument that starts the server, and the one that asks the person.
pub const SERVE: &str = "--mcp";
pub const APPROVE: &str = "--approve";
/// Shows what was done where nothing is asked.
pub const NOTICE: &str = "--notice";

/// The JSON line the server hands a window it starts.
pub fn read_line() -> Option<Value> {
    let mut line = String::new();
    std::io::stdin().lock().read_line(&mut line).ok()?;
    serde_json::from_str(&line).ok()
}

const INSTRUCTIONS: &str = "Rumbo does Git, Jira and pull request work in one call. \
It shows the person everything in a window and waits for their approval, so call it \
directly instead of asking first. What the person set to automatic is done at \
once: send only what they asked for. If you do not know the changes yet, status with \
diff=true is enough to write the texts: do not run git, gh or Jira commands for it.";

/// What the reading thread and the one that works share.
#[derive(Default)]
struct Shared {
    /// The request being asked about, and the window asking.
    asking: Option<Child>,
    current: Option<Value>,
    /// The current request was cancelled, or the client went away.
    cancelled: bool,
    closed: bool,
}

#[derive(Clone, Default)]
struct Session(Arc<Mutex<Shared>>);

impl Session {
    fn lock(&self) -> MutexGuard<'_, Shared> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn cancel(&self, id: Option<&Value>) {
        let mut s = self.lock();
        match id {
            None => s.closed = true,
            Some(id) if s.current.as_ref() != Some(id) => return,
            Some(_) => {}
        }
        s.cancelled = true;
        if let Some(child) = &mut s.asking {
            let _ = child.kill();
        }
    }

    /// Shows `plan` to the person in a window of its own process. Whether
    /// they approved it; closing the window is a no.
    fn ask(&self, plan: &Value) -> Result<bool, String> {
        let fail = |e: std::io::Error| format!("could not open the approval window: {e}");
        let exe = std::env::current_exe().map_err(fail)?;
        let mut answer = String::new();
        // The input stays open while asking: the window closes with it, so
        // it never outlives this process.
        let _input;
        let mut output;
        {
            let mut s = self.lock();
            if s.cancelled {
                return Ok(false);
            }
            let mut child = Command::new(exe)
                .arg(APPROVE)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .map_err(fail)?;
            let (Some(mut stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
                return Err("could not talk to the approval window".into());
            };
            writeln!(stdin, "{plan}")
                .and_then(|()| stdin.flush())
                .map_err(fail)?;
            _input = stdin;
            output = stdout;
            s.asking = Some(child);
        }
        let _ = output.read_to_string(&mut answer);
        let mut s = self.lock();
        if let Some(mut child) = s.asking.take() {
            let _ = child.wait();
        }
        Ok(!s.cancelled && answer.trim() == "yes")
    }
}

/// Answers requests until the client closes the input.
pub fn serve() {
    let (tx, rx) = mpsc::channel::<Value>();
    let session = Session::default();
    let reader = session.clone();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines() {
            let Ok(line) = line else { break };
            if line.trim().is_empty() {
                continue;
            }
            let Ok(msg) = serde_json::from_str::<Value>(&line) else {
                send(
                    &json!({ "jsonrpc": "2.0", "id": null, "error": { "code": -32700, "message": "invalid JSON" } }),
                );
                continue;
            };
            match msg["method"].as_str() {
                // Answered at once, even while the person decides.
                Some("ping") => reply(&msg["id"], Ok(json!({}))),
                Some("notifications/cancelled") => reader.cancel(Some(&msg["params"]["requestId"])),
                _ => {
                    if tx.send(msg).is_err() {
                        break;
                    }
                }
            }
        }
        reader.cancel(None);
    });
    for msg in rx {
        // A notification needs no answer.
        if msg.get("id").is_none() {
            continue;
        }
        {
            let mut s = session.lock();
            s.cancelled = s.closed;
            s.current = Some(msg["id"].clone());
        }
        let params = &msg["params"];
        let result = match msg["method"].as_str().unwrap_or_default() {
            "initialize" => Ok(hello(params)),
            "tools/list" => Ok(json!({ "tools": tools(&Settings::load()) })),
            "tools/call" => call(params, &session),
            _ => Err((-32601, "method not found".to_string())),
        };
        session.lock().current = None;
        reply(&msg["id"], result);
    }
}

fn send(message: &Value) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{message}").and_then(|()| out.flush());
}

fn reply(id: &Value, result: Result<Value, (i64, String)>) {
    let mut message = json!({ "jsonrpc": "2.0", "id": id });
    match result {
        Ok(v) => message["result"] = v,
        Err((code, text)) => message["error"] = json!({ "code": code, "message": text }),
    }
    send(&message);
}

fn hello(params: &Value) -> Value {
    let asked = params["protocolVersion"].as_str().unwrap_or_default();
    let version = VERSIONS
        .into_iter()
        .find(|v| *v == asked)
        .unwrap_or(VERSIONS[0]);
    json!({
        "protocolVersion": version,
        "capabilities": { "tools": {} },
        "serverInfo": { "name": "rumbo", "version": env!("CARGO_PKG_VERSION") },
        "instructions": INSTRUCTIONS,
    })
}

/// The tools. Every word here is read by the AI in every conversation:
/// keep it short.
fn tools(settings: &Settings) -> Value {
    // The languages the person chose in "Your AI".
    let told = |d: &str, code: &Option<String>| match crate::suggest::named(code.as_deref()) {
        Some(l) => format!("{d}. Write in {l}"),
        None => d.to_string(),
    };
    let commits = |d: &str| told(d, &settings.commit_language);
    let cards = |d: &str| told(d, &settings.card_language);
    let text = |d: &str| json!({ "type": "string", "description": d });
    let list =
        |d: &str| json!({ "type": "array", "items": { "type": "string" }, "description": d });
    let repo = text("Repository folder; default: the current one");
    let pr_repo = repo.clone();
    let prefix = text("Branch prefix such as fix or feat");
    let card = json!({
        "title": text(&cards("Short")),
        "description": text(&cards("Markdown")),
        "type": text("Default: task"),
        "project": text("Jira project key, only if the folder uses several"),
        "subtasks": list(&cards("Titles")),
    });
    let mut new_card = card.clone();
    new_card["repo"] = repo.clone();
    new_card["branch"] =
        json!({ "type": "boolean", "description": "Also make its branch and switch to it" });
    new_card["prefix"] = prefix.clone();
    json!([
        {
            "name": "status",
            "description": "Branch, its Jira card, changed files and what is not pushed, in a few lines. Use diff=true instead of git diff to write the texts for submit.",
            "inputSchema": { "type": "object", "properties": {
                "repo": repo,
                "diff": { "type": "boolean", "description": "Also the changed lines, shortened" },
            } },
            "annotations": { "readOnlyHint": true },
        },
        {
            "name": "submit",
            "description": "In one call: Jira card, its branch, commit, push and pull request. Every part is optional: leave out what is not wanted or already done. {key} in message and pr becomes the card's key.",
            "inputSchema": { "type": "object", "properties": {
                "repo": repo,
                "card": { "type": "object", "properties": card, "required": ["title"], "description": "New card; its branch is made too" },
                "prefix": prefix,
                "branch": text("Name of a new branch, only without card"),
                "message": text(&commits("Commit message: summary, blank line, details")),
                "files": list("What to commit; default: the staged files, or else every change"),
                "push": { "type": "boolean", "description": "Default true" },
                "pr": { "type": "object", "properties": {
                    "title": text(&commits("Short")),
                    "body": text(&commits("Markdown")),
                    "base": text("Default: the branch it started from if pushed, or else the main one"),
                    "draft": { "type": "boolean" },
                }, "required": ["title"] },
            } },
        },
        {
            "name": "new_card",
            "description": "Makes a Jira card, with its branch if wanted, without committing.",
            "inputSchema": { "type": "object", "properties": new_card, "required": ["title"] },
        },
        {
            "name": "pull_requests",
            "description": "The open pull requests, a line each; with number, that one's text, comments and checks that did not pass.",
            "inputSchema": { "type": "object", "properties": {
                "repo": pr_repo,
                "number": { "type": "integer" },
            } },
            "annotations": { "readOnlyHint": true },
        },
        {
            "name": "change_pull_requests",
            "description": "Does one thing to one or several pull requests, in the order given. Merging a stack: list them from the bottom up in one call; each is pointed to the right base by itself. The person may be asked to approve it first.",
            "inputSchema": { "type": "object", "properties": {
                "repo": pr_repo,
                "numbers": { "type": "array", "items": { "type": "integer" } },
                "action": { "type": "string", "enum": ["merge", "close", "reopen", "ready", "draft", "comment", "approve", "request_changes", "edit", "retarget", "rerun", "delete_branch"], "description": "rerun: the checks that failed" },
                "text": text("The comment, review or new description"),
                "title": text("New title, for edit"),
                "base": text("New base branch, for retarget"),
                "method": { "type": "string", "enum": ["merge", "squash", "rebase"] },
                "delete_branch": { "type": "boolean", "description": "Default true when merging" },
            }, "required": ["numbers", "action"] },
        },
    ])
}

fn call(params: &Value, session: &Session) -> Result<Value, (i64, String)> {
    let args = &params["arguments"];
    let result = match params["name"].as_str().unwrap_or_default() {
        "status" => {
            find_repo(args).and_then(|r| work::status(&r, &Settings::load(), args["diff"] == true))
        }
        "submit" => submit(args, session),
        "new_card" => submit(&card_alone(args), session),
        "pull_requests" => find_repo(args).and_then(|r| pulls::read(&r, args)),
        "change_pull_requests" => change_prs(args, session),
        name => return Err((-32602, format!("unknown tool: {name}"))),
    };
    let (text, failed) = match result {
        Ok(text) => (text, false),
        Err(text) => (text, true),
    };
    Ok(json!({ "content": [{ "type": "text", "text": text }], "isError": failed }))
}

/// `new_card`'s arguments as `submit`'s.
fn card_alone(args: &Value) -> Value {
    json!({
        "repo": args["repo"],
        "card": args,
        "prefix": args["prefix"],
        "only_card": args["branch"].as_bool() != Some(true),
        "push": false,
    })
}

/// Tells the person what was done, without waiting for them. The work is
/// done already: a window that cannot open changes nothing.
fn show(notice: Value) {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let child = Command::new(exe)
        .arg(NOTICE)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    let Ok(mut child) = child else { return };
    if let Some(mut stdin) = child.stdin.take() {
        let _ = writeln!(stdin, "{notice}");
    }
    std::thread::spawn(move || child.wait());
}

fn submit(args: &Value, session: &Session) -> Result<String, String> {
    let settings = Settings::load();
    let plan = work::plan(&find_repo(args)?, args, &settings)?;
    let mut so_far = plan.start();
    let free = plan.free(&settings);
    if !free.is_empty() {
        if session.lock().cancelled {
            return Err("Cancelled. Nothing was done.".into());
        }
        let result = plan.run(&mut so_far, &free);
        if result.is_err() || so_far.left.is_empty() {
            show(notice::message(plan.root(), &result));
            return result;
        }
    }
    match session.ask(&plan.describe(&so_far)) {
        Ok(true) => plan.run(&mut so_far, &AiStep::ALL),
        Ok(false) if so_far.done.is_empty() => {
            Err("The person did not approve it. Nothing was done. Ask what to change.".into())
        }
        Ok(false) => {
            Err(so_far.stopped("The person did not approve the rest. Ask what to change."))
        }
        Err(e) => Err(so_far.stopped(&e)),
    }
}

/// Asked, except what the person set to automatic.
fn change_prs(args: &Value, session: &Session) -> Result<String, String> {
    let settings = Settings::load();
    let plan = pulls::plan(&find_repo(args)?, args, &settings)?;
    if plan.free(&settings) {
        let result = plan.run(|| session.lock().cancelled);
        show(notice::message(plan.root(), &result));
        return result;
    }
    if !session.ask(&plan.describe())? {
        return Err("The person did not approve it. Nothing was done. Ask what to change.".into());
    }
    plan.run(|| session.lock().cancelled)
}

/// The repository named, the one the AI works in, or the only one inside
/// that folder.
fn find_repo(args: &Value) -> Result<PathBuf, String> {
    let start = match args["repo"].as_str().filter(|r| !r.is_empty()) {
        Some(path) => PathBuf::from(path),
        None => std::env::current_dir().map_err(|e| e.to_string())?,
    };
    if let Ok(repo) = rumbo_core::read::open(&start) {
        return Ok(rumbo_core::read::root(&repo));
    }
    let mut inside = rumbo_core::scan::find_repos(&start);
    match inside.len() {
        0 => Err(format!("{} is not a Git repository", start.display())),
        1 => Ok(inside.remove(0)),
        _ => {
            let names: Vec<String> = inside.iter().map(|p| p.display().to_string()).collect();
            Err(format!(
                "Several repositories here, pass one as `repo`:\n{}",
                names.join("\n")
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speaks_the_version_the_client_asks_for() {
        let hi = |v: &str| hello(&json!({ "protocolVersion": v }))["protocolVersion"].clone();
        assert_eq!(hi("2024-11-05"), "2024-11-05");
        assert_eq!(hi("1999-01-01"), VERSIONS[0]);
    }

    #[test]
    fn tools_stay_short() {
        let mut chosen = Settings::default();
        chosen.commit_language = Some("en".into());
        chosen.card_language = Some("es".into());
        let told = tools(&chosen)[1]["inputSchema"]["properties"].to_string();
        assert!(told.contains("details. Write in English"));
        assert!(told.contains("Markdown. Write in Spanish"));
        let tools = tools(&Settings::default());
        assert_eq!(tools.as_array().unwrap().len(), 5);
        // About 4 characters a token: they are in every conversation.
        assert!(
            tools.to_string().len() < 4800,
            "{}",
            tools.to_string().len()
        );
    }

    #[test]
    fn a_card_alone_neither_pushes_nor_branches() {
        let v = card_alone(&json!({ "title": "x" }));
        assert_eq!((&v["push"], &v["only_card"]), (&json!(false), &json!(true)));
        let v = card_alone(&json!({ "title": "x", "branch": true }));
        assert_eq!(v["only_card"], false);
    }

    #[test]
    fn unknown_tools_are_refused() {
        assert!(call(&json!({ "name": "rm" }), &Session::default()).is_err());
    }
}
