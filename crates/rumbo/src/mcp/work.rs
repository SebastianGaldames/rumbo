//! What the tools do: a short status, and a plan made of a card, a branch,
//! a commit, a push and a pull request, checked as far as possible before
//! the person sees it, then run in that order. A step that fails stops the
//! rest and says what is done already; nothing is undone or forced.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use rumbo_config::{AiStep, Settings};
use rumbo_core::forge::{self, Forge, NewPr, Problem};
use rumbo_core::jira::card::Extras;
use rumbo_core::jira::{Login, NewCard, Stage, card_url};
use rumbo_core::{ChangeKind, FileChange, read, sync, tasks, write};
use serde_json::{Value, json};

use crate::{branch_prefix, jira_link};

/// Files listed at most in a status.
const MAX_FILES: usize = 60;
/// Characters of a tool's error that are worth reading.
const MAX_ERROR: usize = 600;

/// The path as Rumbo's settings write it (the case of a drive letter or a
/// link may differ), so the folder's Jira is found.
fn find_known(root: &Path, settings: &Settings) -> Option<PathBuf> {
    let real = |p: &Path| std::fs::canonicalize(p).ok();
    let wanted = real(root)?;
    let repos = settings.projects.iter().flat_map(|p| &p.repos);
    let open = settings.session.iter().flat_map(|s| &s.groups);
    repos
        .chain(&settings.recent_repos)
        .chain(open.flat_map(|g| &g.listed))
        .chain(settings.jira_links.iter().map(|l| &l.place))
        .chain(settings.ai_places.iter().map(|p| &p.place))
        .find(|p| real(p).as_ref() == Some(&wanted))
        .cloned()
}

fn known_path(root: &Path, settings: &Settings) -> PathBuf {
    find_known(root, settings).unwrap_or_else(|| root.to_path_buf())
}

fn login_of(root: &Path, settings: &Settings) -> Option<Login> {
    let place = jira_link::place_in(settings, &known_path(root, settings)).0;
    jira_link::login_in(settings, &place)
}

/// What the person lets their AI do in this folder without asking: nothing
/// where Rumbo never was.
pub(super) fn automatic<'a>(root: &Path, settings: &'a Settings) -> &'a [AiStep] {
    let known = find_known(root, settings);
    let (place, _) = jira_link::place_in(settings, known.as_deref().unwrap_or(root));
    if known.is_none() && place == root {
        return &[];
    }
    settings.ai_steps(&place)
}

pub fn short(e: impl std::fmt::Display) -> String {
    let text = e.to_string();
    match text.char_indices().nth(MAX_ERROR) {
        Some((i, _)) => format!("{}…", &text[..i]),
        None => text,
    }
}

fn letter(kind: ChangeKind) -> &'static str {
    match kind {
        ChangeKind::Added => "A",
        ChangeKind::Modified => "M",
        ChangeKind::Deleted => "D",
        ChangeKind::Renamed => "R",
        ChangeKind::Untracked => "?",
        ChangeKind::Conflicted => "C",
    }
}

/// The card a branch is for, of the folder's projects.
pub fn card_of(branch: &str, login: &Login) -> Option<String> {
    tasks::find_key(branch, &login.projects)
        .filter(|k| k.rsplit_once('-').is_some_and(|(p, _)| login.covers(p)))
}

/// The branch pull requests go into when nothing else is said.
fn main_branch(root: &Path, remote: &str) -> Option<String> {
    forge::default_branch(root, remote).or_else(|| {
        let refs = read::refs(&read::open(root).ok()?).ok()?;
        let name = read::base_ref(&refs)?.name.clone();
        let local = name.strip_prefix(&format!("{remote}/"));
        Some(local.map(str::to_string).unwrap_or(name))
    })
}

/// The branch what is written to it is always asked for.
pub fn is_main(root: &Path, name: &str) -> bool {
    let remotes = write::run(root, &["remote"]).unwrap_or_default();
    matches!(name, "" | "main" | "master" | "trunk")
        || remotes
            .lines()
            .any(|r| main_branch(root, r).as_deref() == Some(name))
}

/// Characters of changes a status shows at most, shared among the files.
pub const MAX_DIFF: usize = 12_000;
/// Characters of a changed line worth reading.
const MAX_LINE: usize = 140;

/// The changed lines of each file, cut short: enough to say what changed in
/// a commit or a card, for a fraction of a full diff.
///
/// `staged`: as they are staged, not as they are on disk. `max`: its
/// characters, more or less.
pub fn digest(root: &Path, files: &[FileChange], staged: bool, max: usize) -> String {
    let clip = |line: &str| -> String { line.chars().take(MAX_LINE).collect() };
    let texts: Vec<(&FileChange, Vec<String>)> = files
        .iter()
        .take(MAX_FILES)
        .filter(|f| f.kind != ChangeKind::Deleted && !looks_secret(&f.path))
        .map(|f| {
            let lines = if f.kind == ChangeKind::Untracked && !staged {
                let text = std::fs::read_to_string(root.join(&f.path)).unwrap_or_default();
                text.lines().map(|l| clip(&format!("+{l}"))).collect()
            } else {
                let args = [
                    "diff",
                    "--no-color",
                    "--no-ext-diff",
                    "-U0",
                    // Works before the first commit too.
                    if staged { "--cached" } else { "HEAD" },
                    "--",
                    &f.path,
                ];
                let text = write::run(root, &args).unwrap_or_default();
                // From the first block on; its header names the function.
                text.lines()
                    .skip_while(|l| !l.starts_with("@@"))
                    .map(
                        |l| match l.strip_prefix("@@").and_then(|r| r.split_once("@@")) {
                            Some((_, place)) => clip(&format!("@@{place}")),
                            None => clip(l),
                        },
                    )
                    .collect()
            };
            (f, lines)
        })
        .filter(|(_, lines): &(_, Vec<String>)| !lines.is_empty())
        .collect();
    // The short ones first: what they do not use goes to the long ones.
    let size = |lines: &[String]| lines.iter().map(|l| l.len() + 1).sum::<usize>();
    let mut order: Vec<usize> = (0..texts.len()).collect();
    order.sort_by_key(|&i| size(&texts[i].1));
    let mut left = max;
    let mut out = String::new();
    for (n, &i) in order.iter().enumerate() {
        let (file, lines) = &texts[i];
        let share = left / (order.len() - n);
        let mut used = 0;
        let shown = lines.iter().take_while(|l| {
            used += l.len() + 1;
            used <= share
        });
        let shown: Vec<&str> = shown.map(String::as_str).collect();
        left -= shown.iter().map(|l| l.len() + 1).sum::<usize>();
        let _ = write!(out, "\n--- {}\n{}\n", file.path, shown.join("\n"));
        if shown.len() < lines.len() {
            let _ = writeln!(out, "(… {} more lines)", lines.len() - shown.len());
        }
    }
    out
}

pub fn status(root: &Path, settings: &Settings, diff: bool) -> Result<String, String> {
    let work = read::working(root).map_err(short)?;
    let plan = sync::push_plan(root).map_err(short)?;
    let mut out = format!("repo: {}\n", root.display());
    let branch = plan.branch.as_deref().unwrap_or("(detached)");
    let _ = match &plan.upstream {
        Some(u) => writeln!(
            out,
            "branch: {branch} -> {} ({} to push, {} to pull)",
            u.name, plan.ahead, plan.behind
        ),
        None => writeln!(out, "branch: {branch} (not on a remote)"),
    };
    if let Some(remote) = &plan.default_remote
        && let Some(main) = main_branch(root, remote)
        && main != branch
    {
        let _ = writeln!(out, "main branch: {main}");
    }
    if let Some(login) = login_of(root, settings) {
        let _ = match card_of(branch, &login) {
            Some(key) => writeln!(out, "card: {key}"),
            None => writeln!(
                out,
                "card: none (Jira project {})",
                login.projects.join(", ")
            ),
        };
        let _ = writeln!(
            out,
            "prefixes: {}",
            branch_prefix::list_in(settings).join(" ")
        );
    }
    let files = read::merged(&work);
    let staged = match (files.len(), work.staged.len()) {
        (0, _) => return Ok(out + "changes: none"),
        (_, 0) => String::new(),
        (_, n) => format!(", {n} staged (marked *)"),
    };
    let _ = writeln!(out, "changes: {}{staged}", files.len());
    let counts =
        write::run(root, &["diff", "--numstat", "--no-renames", "HEAD"]).unwrap_or_default();
    for f in files.iter().take(MAX_FILES) {
        let mark = if work.staged.iter().any(|s| s.path == f.path) {
            "*"
        } else {
            ""
        };
        let _ = write!(out, "{mark}{} {}", letter(f.kind), f.path);
        let lines = counts.lines().find_map(|l| {
            let mut parts = l.splitn(3, '\t');
            let (add, del) = (parts.next()?, parts.next()?);
            (parts.next()? == f.path && add != "-").then(|| format!(" +{add} -{del}"))
        });
        out.push_str(&lines.unwrap_or_default());
        out.push('\n');
    }
    if files.len() > MAX_FILES {
        let _ = writeln!(out, "and {} more", files.len() - MAX_FILES);
    }
    if diff {
        out.push_str(&digest(root, &files, false, MAX_DIFF));
    }
    Ok(out.trim_end().to_string())
}

/// Names that usually hold passwords or keys: never committed unless named.
pub fn looks_secret(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path).to_lowercase();
    let example = ["example", "sample", "template"]
        .iter()
        .any(|w| name.contains(w));
    !example
        && (name == ".env"
            || name.starts_with(".env.")
            || name.starts_with("id_rsa")
            || name.starts_with("id_ed25519")
            || matches!(name.as_str(), "credentials.json" | ".npmrc" | ".netrc")
            || [".pem", ".key", ".pfx", ".p12", ".keystore"]
                .iter()
                .any(|e| name.ends_with(e)))
}

struct CardPlan {
    login: Login,
    new: NewCard,
    subtasks: Vec<String>,
}

/// How the new branch is named.
enum BranchPlan {
    Named(String),
    /// From the card, once its key is known.
    Card {
        format: String,
        prefix: String,
        known: Vec<String>,
    },
}

struct CommitPlan {
    message: String,
    files: Vec<FileChange>,
    /// Commit what is staged, as it is.
    staged: bool,
    /// Left out because they look like secrets.
    skipped: Vec<String>,
}

pub struct Plan {
    root: PathBuf,
    /// Where the repository was when the plan was made.
    from: Option<String>,
    head: String,
    logins: Vec<String>,
    card: Option<CardPlan>,
    branch: Option<BranchPlan>,
    commit: Option<CommitPlan>,
    /// The remote to publish to, or `None` inside for the branch's own.
    push: Option<Option<String>>,
    /// All of it is on the remote already: pushing sends nothing.
    pushed: bool,
    pr: Option<(Forge, NewPr)>,
}

fn words(v: &Value) -> Option<String> {
    v.as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn many(v: &Value) -> Vec<String> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(words)
        .collect()
}

fn head(root: &Path) -> String {
    write::run(root, &["rev-parse", "--verify", "--quiet", "HEAD"])
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

fn has_ref(root: &Path, full: &str) -> bool {
    write::run(root, &["show-ref", "--verify", "--quiet", full]).is_ok()
}

/// Checks what was asked and works out the rest.
pub fn plan(root: &Path, args: &Value, settings: &Settings) -> Result<Plan, String> {
    let sync = sync::push_plan(root).map_err(short)?;
    let from = sync.branch.clone();
    let card = match &args["card"] {
        v if v.is_object() => Some(plan_card(root, v, settings)?),
        _ => None,
    };
    let named = words(&args["branch"]);
    let prefix = match words(&args["prefix"]) {
        Some(p) => tasks::clean_prefix(&p).unwrap_or_default(),
        None => branch_prefix::start_in(settings),
    };
    let branch = match (&card, named) {
        (Some(_), Some(_)) => {
            return Err("The card names its branch: pass `prefix`, not `branch`.".into());
        }
        (Some(_), None) if args["only_card"] == true => None,
        (Some(_), None) => Some(BranchPlan::Card {
            format: settings.branch_format.clone().unwrap_or_default(),
            prefix,
            known: branch_prefix::list_in(settings),
        }),
        (None, Some(name)) if !write::valid_ref_name(&name) => {
            return Err(format!("{name} is not a valid branch name"));
        }
        (None, Some(name)) if has_ref(root, &format!("refs/heads/{name}")) => {
            return Err(format!("The branch {name} already exists"));
        }
        (None, name) => name.map(BranchPlan::Named),
    };
    let commit = match words(&args["message"]) {
        Some(message) => Some(plan_commit(root, message, &args["files"])?),
        None => None,
    };
    if branch.is_none() && from.is_none() && commit.is_some() {
        return Err("No branch is checked out: pass `branch` or `card`.".into());
    }
    let wants_pr = args["pr"].is_object();
    // A card alone, or a branch alone, stays on this computer.
    let push =
        wants_pr || (args["push"].as_bool() != Some(false) && (commit.is_some() || card.is_none()));
    let push = match push {
        false => None,
        true if branch.is_none() && from.is_none() => {
            return Err("No branch is checked out to push.".into());
        }
        true if branch.is_none() && sync.upstream.is_some() => {
            if sync.behind > 0 {
                return Err(format!(
                    "The remote branch has {} commits this one lacks: pull first.",
                    sync.behind
                ));
            }
            Some(None)
        }
        true => match &sync.default_remote {
            Some(remote) => Some(Some(remote.clone())),
            None => return Err("The repository has no remote: pass push=false and no pr.".into()),
        },
    };
    let pr = match &args["pr"] {
        v if v.is_object() => Some(plan_pr(
            root,
            v,
            from.as_deref(),
            branch.is_some(),
            settings,
        )?),
        _ => None,
    };
    if card.is_none() && branch.is_none() && commit.is_none() && pr.is_none() && sync.ahead == 0 {
        return Err("Nothing to do: no card, branch, message or pr, and nothing to push.".into());
    }
    let pushed = branch.is_none() && commit.is_none() && sync.upstream.is_some() && sync.ahead == 0;
    Ok(Plan {
        pushed,
        root: root.to_path_buf(),
        head: head(root),
        logins: settings.github_accounts.clone(),
        from,
        card,
        branch,
        commit,
        push,
        pr,
    })
}

fn plan_card(root: &Path, v: &Value, settings: &Settings) -> Result<CardPlan, String> {
    let title = words(&v["title"]).ok_or("The card needs a title.")?;
    let login = login_of(root, settings)
        .ok_or("This folder has no Jira chosen in Rumbo: leave `card` out, or the person can connect one there.")?;
    let project = match words(&v["project"]).map(|p| p.to_uppercase()) {
        Some(p) if login.covers(&p) => p,
        None if login.projects.len() == 1 => login.projects[0].clone(),
        _ => {
            return Err(format!(
                "Pass the card's `project`, one of: {}",
                login.projects.join(", ")
            ));
        }
    };
    let types = login
        .card_types(&project)
        .map_err(|e| format!("Jira: {}", short(e)))?;
    let kind = match words(&v["type"]) {
        Some(name) => types
            .iter()
            .find(|t| t.name.to_lowercase() == name.to_lowercase()),
        None => types.first(),
    };
    let Some(kind) = kind.cloned() else {
        let names: Vec<&str> = types.iter().map(|t| t.name.as_str()).collect();
        return Err(format!("Card types in {project}: {}", names.join(", ")));
    };
    Ok(CardPlan {
        login,
        new: NewCard {
            project,
            kind,
            title,
            description: words(&v["description"]).unwrap_or_default(),
            mine: true,
            statuses: Vec::new(),
        },
        subtasks: many(&v["subtasks"]),
    })
}

fn plan_commit(root: &Path, message: String, files: &Value) -> Result<CommitPlan, String> {
    let work = read::working(root).map_err(short)?;
    let all = read::merged(&work);
    if all.is_empty() {
        return Err("There are no changes to commit: leave `message` out.".into());
    }
    if let Some(f) = all.iter().find(|f| f.kind == ChangeKind::Conflicted) {
        return Err(format!("{} has conflicts to resolve first.", f.path));
    }
    let wanted: Vec<String> = many(files)
        .iter()
        .map(|f| {
            f.replace('\\', "/")
                .trim_start_matches("./")
                .trim_end_matches('/')
                .to_string()
        })
        .collect();
    let plan = |files, staged, skipped| CommitPlan {
        message,
        files,
        staged,
        skipped,
    };
    if wanted.is_empty() {
        if !work.staged.is_empty() {
            return Ok(plan(work.staged.clone(), true, Vec::new()));
        }
        let (secret, files): (Vec<_>, Vec<_>) =
            all.into_iter().partition(|f| looks_secret(&f.path));
        let secret: Vec<String> = secret.into_iter().map(|f| f.path).collect();
        if files.is_empty() {
            return Err(format!(
                "Only files that look like secrets changed: {}",
                secret.join(", ")
            ));
        }
        return Ok(plan(files, false, secret));
    }
    let inside = |f: &FileChange, w: &String| {
        w == "."
            || f.path == *w
            || f.path
                .strip_prefix(w.as_str())
                .is_some_and(|r| r.starts_with('/'))
    };
    if let Some(w) = wanted.iter().find(|w| !all.iter().any(|f| inside(f, w))) {
        return Err(format!("{w} has no changes."));
    }
    let chosen = |f: &&FileChange| wanted.iter().any(|w| inside(f, w));
    if let Some(f) = work.staged.iter().find(|f| !chosen(f)) {
        return Err(format!(
            "{} is staged but not in `files`: add it, or leave `files` out to commit what is staged.",
            f.path
        ));
    }
    let files = all.iter().filter(chosen).cloned().collect();
    Ok(plan(files, false, Vec::new()))
}

fn plan_pr(
    root: &Path,
    v: &Value,
    from: Option<&str>,
    new_branch: bool,
    settings: &Settings,
) -> Result<(Forge, NewPr), String> {
    let mut title = words(&v["title"]).ok_or("The pull request needs a title.")?;
    let forge =
        forge::detect(root).map_err(|e| format!("Pull requests are not available: {e:?}"))?;
    let on_remote = |b: &str| has_ref(root, &format!("refs/remotes/{}/{b}", forge.remote));
    let main = main_branch(root, &forge.remote);
    let base = match words(&v["base"]) {
        Some(b) => b,
        // Made on top of a branch of its own: the pull request shows only
        // what is new.
        None => from
            .filter(|b| new_branch && on_remote(b))
            .map(str::to_string)
            .or(main)
            .ok_or("Pass the pull request's `base`.")?,
    };
    if !on_remote(&base) {
        return Err(format!(
            "The base branch {base} is not on {}.",
            forge.remote
        ));
    }
    if !new_branch {
        if from == Some(base.as_str()) {
            return Err(format!(
                "{base} cannot go into itself: pass `card` or `branch`."
            ));
        }
        // Like the app's form: the card's key goes in the title.
        if let Some(login) = login_of(root, settings)
            && let Some(key) = from.and_then(|b| card_of(b, &login))
        {
            title = with_key(&title.replace("{key}", &key), &key);
        }
    }
    let new = NewPr {
        title,
        body: words(&v["body"]).unwrap_or_default(),
        head: from.unwrap_or_default().to_string(),
        base,
        draft: v["draft"] == true,
    };
    Ok((forge, new))
}

fn with_key(title: &str, key: &str) -> String {
    if title.to_uppercase().contains(key) {
        title.to_string()
    } else {
        format!("{key} {title}")
    }
}

impl Plan {
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// What is asked for, in the order it is done.
    fn asked(&self) -> Vec<AiStep> {
        let has = |step: &AiStep| match step {
            AiStep::Card => self.card.is_some(),
            AiStep::Branch => self.branch.is_some(),
            AiStep::Commit => self.commit.is_some(),
            AiStep::Push => self.push.is_some(),
            AiStep::Pr => self.pr.is_some(),
            // Not part of sending work: `pulls` does the others.
            _ => false,
        };
        AiStep::ALL.into_iter().filter(has).collect()
    }

    /// What may be done without asking: the first steps, up to one the
    /// person did not set to automatic in this folder. Nothing at all when
    /// a file looks like a secret or the main branch would be written.
    pub fn free(&self, settings: &Settings) -> Vec<AiStep> {
        let secret = self.commit.as_ref().is_some_and(|c| {
            !c.skipped.is_empty() || c.files.iter().any(|f| looks_secret(&f.path))
        });
        if secret || self.touches_main() {
            return Vec::new();
        }
        let on = automatic(&self.root, settings);
        let free = |s: &AiStep| on.contains(s) || (*s == AiStep::Push && self.pushed);
        let mut steps: Vec<_> = self.asked().into_iter().take_while(free).collect();
        // Sending nothing is not worth a notice of its own.
        if steps == [AiStep::Push] && self.pushed {
            steps.clear();
        }
        steps
    }

    fn touches_main(&self) -> bool {
        if self.commit.is_none() && self.push.is_none() {
            return false;
        }
        let on = match &self.branch {
            // Made from a card: never the main one.
            Some(BranchPlan::Card { .. }) => return false,
            Some(BranchPlan::Named(name)) => name.clone(),
            None => self.from.clone().unwrap_or_default(),
        };
        // A branch may follow one with another name.
        let target = sync::upstream(&self.root)
            .filter(|_| self.branch.is_none())
            .and_then(|u| Some(u.name.split_once('/')?.1.to_string()));
        is_main(&self.root, &on) || target.is_some_and(|t| is_main(&self.root, &t))
    }

    /// The new branch's name for a card's key.
    fn branch_name(&self, key: &str) -> Option<String> {
        Some(match self.branch.as_ref()? {
            BranchPlan::Named(name) => name.clone(),
            BranchPlan::Card {
                format,
                prefix,
                known,
            } => {
                let title = self.card.as_ref().map_or("", |c| c.new.title.as_str());
                tasks::with_prefix(&tasks::branch_name(format, key, title), prefix, known)
            }
        })
    }

    /// The card's key: the new one's, or the current branch's.
    fn filled(&self, text: &str, key: Option<&str>) -> String {
        let current = || tasks::find_key(self.from.as_deref().unwrap_or_default(), &[]);
        match key.map(str::to_string).or_else(current) {
            Some(key) => text.replace("{key}", &key),
            None => text.replace("{key}", "").trim().to_string(),
        }
    }

    fn pr_title(&self, key: Option<&str>) -> String {
        let title = self.pr.as_ref().map_or("", |(_, p)| p.title.as_str());
        let title = self.filled(title, key);
        match key {
            Some(key) => with_key(&title, key),
            None => title,
        }
    }

    pub fn start(&self) -> Progress {
        Progress {
            left: self.asked(),
            done: Vec::new(),
            key: None,
            at: (self.from.clone(), self.head.clone()),
        }
    }

    /// What the person approves, for the window: what is left to do, and
    /// what was done already.
    pub fn describe(&self, so_far: &Progress) -> Value {
        // Jira gives the number: `KEY-N` until then.
        let key = so_far.key.clone();
        let key = key.or(self.card.as_ref().map(|c| format!("{}-N", c.new.project)));
        let key = key.as_deref();
        let branch = self.branch_name(key.unwrap_or_default());
        let on = branch.clone().or(self.from.clone()).unwrap_or_default();
        let name = self.root.file_name().unwrap_or(self.root.as_os_str());
        let left = |step: AiStep| so_far.left.contains(&step);
        let card = self.card.as_ref().filter(|_| left(AiStep::Card));
        let branch = branch.filter(|_| left(AiStep::Branch));
        let commit = self.commit.as_ref().filter(|_| left(AiStep::Commit));
        let push = self.push.as_ref().filter(|_| left(AiStep::Push));
        let pr = self.pr.as_ref().filter(|_| left(AiStep::Pr));
        json!({
            "repo": name.to_string_lossy(),
            "done": so_far.done,
            "card": card.map(|c| json!({
                "project": c.new.project,
                "type": c.new.kind.name,
                "title": c.new.title,
                "description": c.new.description,
                "subtasks": c.subtasks,
                "doing": self.branch.is_some(),
            })),
            "branch": branch.map(|b| json!({ "name": b, "from": self.from })),
            "commit": commit.map(|c| json!({
                "branch": on,
                "message": self.filled(&c.message, key),
                "files": c.files.iter().map(|f| json!([letter(f.kind), f.path])).collect::<Vec<_>>(),
                "skipped": c.skipped,
            })),
            "push": push.map(|r| match r {
                Some(remote) => format!("{remote}/{on}"),
                None => sync::upstream(&self.root).map(|u| u.name).unwrap_or_default(),
            }),
            "pr": pr.map(|(forge, p)| json!({
                "where": forge.web_url(),
                "title": self.pr_title(key),
                "body": self.filled(&p.body, key),
                "base": p.base,
                "draft": p.draft,
            })),
        })
    }

    /// Does the steps in `which` that are left, in order. The answer is what
    /// the AI tells the person.
    pub fn run(&self, so_far: &mut Progress, which: &[AiStep]) -> Result<String, String> {
        match self.steps(so_far, which) {
            Ok(()) => Ok(so_far.done.join("\n")),
            Err(e) => Err(so_far.stopped(&e)),
        }
    }

    fn steps(&self, so_far: &mut Progress, which: &[AiStep]) -> Result<(), String> {
        // The person approved what they saw: not something else.
        if (sync::current_branch(&self.root), head(&self.root)) != so_far.at {
            return Err(
                "The repository changed while the person decided: check status again.".into(),
            );
        }
        while let Some(step) = so_far.left.first().copied().filter(|s| which.contains(s)) {
            self.step(step, so_far)?;
            so_far.left.remove(0);
        }
        so_far.at = (sync::current_branch(&self.root), head(&self.root));
        Ok(())
    }

    fn step(&self, step: AiStep, so_far: &mut Progress) -> Result<(), String> {
        let done = &mut so_far.done;
        match step {
            AiStep::Card => {
                let Some(c) = &self.card else { return Ok(()) };
                let card = c
                    .login
                    .create_card(&c.new)
                    .map_err(|e| format!("Jira: {}", short(e)))?;
                done.push(format!(
                    "card: {} {}",
                    card.key,
                    card_url(&c.login.site, &card.key)
                ));
                let extras = Extras {
                    subtasks: c.subtasks.clone(),
                    ..Extras::default()
                };
                for m in c.login.add_extras(&card.key, &extras) {
                    done.push(format!("not added to the card: {}", m.what));
                }
                so_far.key = Some(card.key);
            }
            AiStep::Branch => {
                let key = so_far.key.as_deref();
                let Some(name) = self.branch_name(key.unwrap_or_default()) else {
                    return Ok(());
                };
                write::create_branch(&self.root, &name, None, true)
                    .map_err(|e| format!("branch {name}: {}", short(e)))?;
                done.push(format!("branch: {name}"));
                // Work started: the card shows it. Not worth stopping for.
                if let (Some(c), Some(key)) = (&self.card, key)
                    && let Ok(moves) = c.login.moves(key)
                    && let Some(m) = moves.iter().find(|m| m.stage == Stage::Doing)
                    && c.login.apply_move(key, &m.id).is_ok()
                {
                    done.push(format!("card moved to: {}", m.status));
                }
            }
            AiStep::Commit => {
                let Some(c) = &self.commit else { return Ok(()) };
                if !c.staged {
                    write::stage(&self.root, &c.files)
                        .map_err(|e| format!("stage: {}", short(e)))?;
                }
                let message = self.filled(&c.message, so_far.key.as_deref());
                write::commit(&self.root, &message, false)
                    .map_err(|e| format!("commit: {}", short(e)))?;
                let id = head(&self.root);
                done.push(format!(
                    "commit: {} ({} files)",
                    id.get(..7).unwrap_or(&id),
                    c.files.len()
                ));
                if !c.skipped.is_empty() {
                    done.push(format!(
                        "left out, may hold secrets: {}",
                        c.skipped.join(", ")
                    ));
                }
            }
            AiStep::Push => {
                let pushed = match &self.push {
                    Some(Some(remote)) => {
                        sync::publish(&self.root, &self.logins, remote, &|_: &str| {})
                    }
                    Some(None) => sync::push(&self.root, &self.logins, &|_: &str| {}),
                    None => return Ok(()),
                };
                let pushed = pushed.map_err(|e| format!("push: {}", short(e)))?;
                done.push(format!("pushed: {}", pushed.target));
            }
            AiStep::Pr => {
                let Some((forge, p)) = &self.pr else {
                    return Ok(());
                };
                let key = so_far.key.as_deref();
                let new = NewPr {
                    title: self.pr_title(key),
                    body: self.filled(&p.body, key),
                    head: sync::current_branch(&self.root).unwrap_or_default(),
                    ..p.clone()
                };
                match forge::create(forge, &self.root, &new) {
                    Ok(made) => done.push(format!("pull request: {}", made.url)),
                    Err(e) if e.problem == Problem::AlreadyExists => done.push(format!(
                        "pull request: it already had one {}",
                        e.url().unwrap_or_default()
                    )),
                    Err(e) => return Err(format!("pull request: {}", short(e))),
                }
            }
            // Never in `asked`.
            _ => {}
        }
        Ok(())
    }
}

/// How far a plan went.
pub struct Progress {
    pub left: Vec<AiStep>,
    /// A line for each thing done.
    pub done: Vec<String>,
    /// The new card's key.
    key: Option<String>,
    /// The branch and commit it was left at.
    at: (Option<String>, String),
}

impl Progress {
    /// The answer when it goes no further, and why.
    pub fn stopped(&self, why: &str) -> String {
        if self.done.is_empty() {
            return format!("{why}\nNothing was done.");
        }
        format!(
            "{why}\nAlready done, do not repeat it (call again without those parts):\n{}",
            self.done.join("\n")
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Folder(PathBuf);
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// A repository with one commit on `main`, pushed to a bare one.
    fn sample(name: &str) -> (Folder, PathBuf) {
        let base = std::env::temp_dir().join(format!("rumbo-mcp-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let repo = base.join("app");
        std::fs::create_dir_all(&repo).unwrap();
        let git = |args: &[&str]| write::run(&repo, args).unwrap();
        git(&["init", "-q", "-b", "main"]);
        git(&["config", "user.name", "Ana"]);
        git(&["config", "user.email", "ana@example.com"]);
        git(&["config", "commit.gpgsign", "false"]);
        std::fs::write(repo.join("a.txt"), "one\n").unwrap();
        git(&["add", "."]);
        git(&["commit", "-q", "-m", "First"]);
        git(&["init", "-q", "--bare", "../remote.git"]);
        git(&["remote", "add", "origin", "../remote.git"]);
        git(&["push", "-q", "-u", "origin", "main"]);
        (Folder(base), repo)
    }

    fn put(repo: &Path, name: &str, text: &str) {
        std::fs::write(repo.join(name), text).unwrap();
    }

    fn all(p: &Plan) -> Result<String, String> {
        p.run(&mut p.start(), &AiStep::ALL)
    }

    fn fails(repo: &Path, args: Value) -> String {
        plan(repo, &args, &Settings::default())
            .err()
            .expect("it should be refused")
    }

    #[test]
    fn status_is_short_and_counts_lines() {
        let (_f, repo) = sample("status");
        let s = Settings::default();
        assert!(status(&repo, &s, false).unwrap().ends_with("changes: none"));
        put(&repo, "a.txt", "one\ntwo\n");
        put(&repo, "b.txt", "new\n");
        write::run(&repo, &["add", "a.txt"]).unwrap();
        let text = status(&repo, &s, false).unwrap();
        assert!(
            text.contains("branch: main -> origin/main (0 to push, 0 to pull)"),
            "{text}"
        );
        assert!(text.contains("changes: 2, 1 staged"), "{text}");
        assert!(
            text.contains("*M a.txt +1 -0") && text.contains("? b.txt"),
            "{text}"
        );
    }

    #[test]
    fn the_digest_is_short_and_holds_no_secrets() {
        let (_f, repo) = sample("digest");
        put(&repo, "a.txt", "one\ntwo\n");
        put(&repo, "long.txt", &"a long line of text\n".repeat(5000));
        put(&repo, ".env", "KEY=hidden\n");
        let text = status(&repo, &Settings::default(), true).unwrap();
        assert!(
            text.contains("--- a.txt\n@@") && text.contains("+two"),
            "{text}"
        );
        assert!(text.contains("more lines)") && !text.contains("hidden"));
        assert!(text.len() < MAX_DIFF + 600, "{}", text.len());
    }

    #[test]
    fn branch_commit_and_push_in_one_go() {
        let (_f, repo) = sample("submit");
        put(&repo, "a.txt", "two\n");
        put(&repo, ".env", "KEY=1\n");
        let args = json!({ "branch": "fix/a", "message": "Change a\n\nWhy." });
        let p = plan(&repo, &args, &Settings::default()).unwrap();
        let shown = p.describe(&p.start());
        assert_eq!(shown["branch"], json!({ "name": "fix/a", "from": "main" }));
        assert_eq!(shown["commit"]["files"], json!([["M", "a.txt"]]));
        assert_eq!(shown["commit"]["skipped"], json!([".env"]));
        assert_eq!(shown["push"], "origin/fix/a");
        let said = all(&p).unwrap();
        assert!(
            said.contains("branch: fix/a") && said.contains("pushed: origin/fix/a"),
            "{said}"
        );
        let log = write::run(&repo, &["log", "-1", "--format=%B", "origin/fix/a"]).unwrap();
        assert_eq!(log.trim(), "Change a\n\nWhy.");
        assert_eq!(read::changes(&repo).unwrap().len(), 1);
    }

    #[test]
    fn only_the_files_named() {
        let (_f, repo) = sample("files");
        put(&repo, "a.txt", "two\n");
        put(&repo, "b.txt", "b\n");
        let p = plan(
            &repo,
            &json!({ "message": "B", "files": ["b.txt"], "push": false }),
            &Settings::default(),
        );
        all(&p.unwrap()).unwrap();
        assert_eq!(read::changes(&repo).unwrap()[0].path, "a.txt");
        assert!(fails(&repo, json!({ "message": "x", "files": ["nope"] })).contains("nope"));
        put(&repo, "c.txt", "c\n");
        write::run(&repo, &["add", "c.txt"]).unwrap();
        assert!(
            fails(&repo, json!({ "message": "x", "files": ["a.txt"] })).contains("c.txt is staged")
        );
    }

    #[test]
    fn refuses_before_asking() {
        let (_f, repo) = sample("refuse");
        assert!(fails(&repo, json!({})).contains("Nothing to do"));
        assert!(fails(&repo, json!({ "message": "x" })).contains("no changes"));
        assert!(fails(&repo, json!({ "branch": "main" })).contains("already exists"));
        assert!(fails(&repo, json!({ "branch": "a b" })).contains("not a valid"));
        assert!(fails(&repo, json!({ "card": { "title": "x" } })).contains("no Jira"));
    }

    #[test]
    fn stops_when_the_repository_moved_meanwhile() {
        let (_f, repo) = sample("moved");
        put(&repo, "a.txt", "two\n");
        let p = plan(&repo, &json!({ "message": "x" }), &Settings::default()).unwrap();
        write::run(&repo, &["switch", "-q", "-c", "other"]).unwrap();
        let e = all(&p).unwrap_err();
        assert!(
            e.contains("changed while") && e.contains("Nothing was done"),
            "{e}"
        );
    }

    #[test]
    fn a_failed_step_says_what_is_done() {
        let (_f, repo) = sample("fail");
        put(&repo, "a.txt", "two\n");
        let p = plan(
            &repo,
            &json!({ "branch": "b", "message": "x" }),
            &Settings::default(),
        )
        .unwrap();
        write::run(&repo, &["remote", "set-url", "origin", "../gone.git"]).unwrap();
        let e = all(&p).unwrap_err();
        assert!(
            e.starts_with("push:") && e.contains("do not repeat") && e.contains("branch: b"),
            "{e}"
        );
    }

    #[test]
    fn alone_only_what_was_chosen_and_nothing_delicate() {
        use AiStep::*;
        let (_f, repo) = sample("alone");
        let mut s = Settings::default();
        let free = |s: &Settings, args: Value| plan(&repo, &args, s).unwrap().free(s);
        put(&repo, "a.txt", "two\n");
        let fine = json!({ "branch": "b", "message": "x" });
        s.set_ai_step(None, Branch, true);
        assert!(free(&s, fine.clone()).is_empty(), "Rumbo never was here");
        s.add_recent(repo.clone());
        assert_eq!(free(&s, fine.clone()), [Branch]);
        s.set_ai_step(None, Push, true);
        assert_eq!(free(&s, fine.clone()), [Branch], "not past the commit");
        s.set_ai_step(Some(&repo), Commit, true);
        assert_eq!(free(&s, fine.clone()), [Branch, Commit, Push]);
        assert!(free(&s, json!({ "message": "x" })).is_empty(), "into main");
        assert!(free(&s, json!({ "message": "x", "push": false })).is_empty());
        put(&repo, ".env", "KEY=1\n");
        assert!(free(&s, fine.clone()).is_empty(), "a secret left out");
        let named = json!({ "branch": "b", "message": "x", "files": [".env"] });
        assert!(free(&s, named).is_empty(), "a secret named");
        std::fs::remove_file(repo.join(".env")).unwrap();
        // Another name here, but it goes to the remote's main.
        let track = ["switch", "-q", "-c", "work", "--track", "origin/main"];
        write::run(&repo, &track).unwrap();
        assert!(free(&s, json!({ "message": "x" })).is_empty());
        for step in [Branch, Commit, Push] {
            s.set_ai_step(Some(&repo), step, false);
        }
        assert!(free(&s, fine).is_empty(), "its own choice wins");
    }

    #[test]
    fn some_steps_alone_and_the_rest_after_asking() {
        let (_f, repo) = sample("parts");
        put(&repo, "a.txt", "two\n");
        let args = json!({ "branch": "b", "message": "x" });
        let p = plan(&repo, &args, &Settings::default()).unwrap();
        let mut so_far = p.start();
        p.run(&mut so_far, &[AiStep::Branch, AiStep::Commit])
            .unwrap();
        assert_eq!(so_far.left, [AiStep::Push]);
        let shown = p.describe(&so_far);
        assert!(shown["branch"].is_null() && shown["commit"].is_null());
        assert_eq!(shown["push"], "origin/b");
        assert_eq!(shown["done"][0], "branch: b");
        assert!(so_far.stopped("No.").contains("do not repeat"));
        let said = p.run(&mut so_far, &AiStep::ALL).unwrap();
        assert!(
            said.contains("branch: b") && said.contains("pushed: origin/b"),
            "{said}"
        );
        // Nothing left to push: it does not hold back what comes after.
        let mut s = Settings::default();
        s.set_ai_step(Some(&repo), AiStep::Branch, true);
        let mut p = plan(&repo, &json!({ "branch": "c" }), &s).unwrap();
        assert_eq!(p.free(&s), [AiStep::Branch]);
        p.pushed = true;
        assert_eq!(p.free(&s), [AiStep::Branch, AiStep::Push]);
    }

    #[test]
    fn secrets_by_name() {
        for name in [
            ".env",
            "web/.env.local",
            "certs/site.pem",
            "id_rsa",
            "credentials.json",
        ] {
            assert!(looks_secret(name), "{name}");
        }
        for name in [".env.example", "src/key.rs", "environment.ts", "monkey.txt"] {
            assert!(!looks_secret(name), "{name}");
        }
    }

    #[test]
    fn keys_go_in_the_title_once() {
        assert_eq!(with_key("Fix it", "AB-1"), "AB-1 Fix it");
        assert_eq!(with_key("Fix it (AB-1)", "AB-1"), "Fix it (AB-1)");
    }
}
