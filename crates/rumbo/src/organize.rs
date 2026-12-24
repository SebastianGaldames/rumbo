//! "Organize changes": a plan of branches and commits for the uncommitted
//! changes, proposed by the person's AI (see `suggest`), and making it real
//! once they agree. Files go whole into one commit. Every new branch starts
//! at the current commit, so each has only its own files. Git does the
//! moving: nothing is forced, and what a failure leaves undone stays as
//! uncommitted changes. In a folder with a Jira, each branch goes with a
//! card: one there is, or a new one, made when the person agrees to the plan
//! and leaves it ticked.

use std::collections::HashSet;
use std::path::Path;

use rumbo_core::{
    Commit, Error, FileChange, Ref, RefKind, RepoSnapshot, WorkingChanges, read, sync, tasks, write,
};
use serde_json::Value;

use crate::card_key::Style;
use crate::mcp::work::{is_main, looks_secret};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PlanCommit {
    pub summary: String,
    pub body: String,
    pub files: Vec<FileChange>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PlanBranch {
    /// `None`: the current branch.
    pub name: Option<String>,
    pub commits: Vec<PlanCommit>,
    /// The card it is for.
    pub key: Option<String>,
    /// Or the one that could be made for it.
    pub offer: Option<Offer>,
}

/// A card that does not exist.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Offer {
    pub project: String,
    pub title: String,
    pub description: String,
    /// It is made with the plan, unless the person unticks it.
    pub wanted: bool,
    /// The key it should get. Jira has the last word when it is made.
    pub key: String,
    /// The branch's name with no card.
    plain: String,
}

/// What is known of the folder's Jira.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Cards {
    /// The folder has one.
    pub on: bool,
    /// The person's open cards: key and title.
    pub open: Vec<(String, String)>,
    /// Where a card can be made.
    pub projects: Vec<String>,
    /// The number the next card of a project should get.
    pub next: Vec<(String, u64)>,
    /// How a card's branch is named.
    pub format: String,
    pub prefixes: Vec<String>,
    /// The prefix when the AI gives none.
    pub prefix: String,
    /// Jira did not answer.
    pub failed: bool,
}

impl Cards {
    pub fn title(&self, key: &str) -> Option<&str> {
        let card = self.open.iter().find(|(k, _)| k == key);
        card.map(|(_, title)| title.as_str())
    }

    /// The key for a new card, after `before` others of the same project.
    /// Without a number (`WEB-N`, `WEB-N2`) when it is not known.
    fn next_key(&self, project: &str, before: u64) -> String {
        match self.next.iter().find(|(p, _)| p == project) {
            Some((_, next)) => format!("{project}-{}", next + before),
            None if before == 0 => format!("{project}-N"),
            None => format!("{project}-N{}", before + 1),
        }
    }

    /// A branch's name for a card, with the prefix of the one proposed.
    fn branch(&self, proposed: &str, key: &str, title: Option<&str>) -> String {
        let (prefix, rest) = tasks::split_prefix(proposed, &self.prefixes);
        let name = tasks::branch_name(&self.format, key, title.unwrap_or(rest));
        let prefix = match prefix {
            // The format has folders of its own.
            _ if self.format.contains('/') => return name,
            "" => &self.prefix,
            prefix => prefix,
        };
        tasks::with_prefix(&name, prefix, &self.prefixes)
    }
}

/// Where the repository was when the plan was asked for.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Place {
    pub branch: String,
    pub head: String,
    pub on_main: bool,
    /// Every changed file.
    pub files: Vec<FileChange>,
    /// Names of the local branches.
    pub taken: Vec<String>,
    /// The card of the current branch.
    pub key: Option<String>,
    /// How this repository writes the card in its commits.
    pub style: Style,
    pub cards: Cards,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Plan {
    pub branches: Vec<PlanBranch>,
    /// Files that stay uncommitted.
    pub left: Vec<FileChange>,
    pub at: Place,
}

/// The branch, or `None` when a plan makes no sense here: no branch, no
/// commit yet, or conflicts to solve first.
pub fn place(repo: &Path) -> Result<Option<Place>, Error> {
    let files = read::merged(&read::working(repo)?);
    let head = write::run(repo, &["rev-parse", "--verify", "--quiet", "HEAD"]);
    let (Some(branch), Ok(head)) = (sync::current_branch(repo), head) else {
        return Ok(None);
    };
    let conflict = |f: &FileChange| f.kind == rumbo_core::ChangeKind::Conflicted;
    if files.iter().any(conflict) {
        return Ok(None);
    }
    let names = write::run(
        repo,
        &["for-each-ref", "--format=%(refname:lstrip=2)", "refs/heads"],
    )?;
    Ok(Some(Place {
        on_main: is_main(repo, &branch),
        branch,
        head: head.trim().to_string(),
        files,
        taken: names.lines().map(str::to_string).collect(),
        ..Place::default()
    }))
}

impl Place {
    /// What may be sent, numbered from 1 in this order.
    pub fn sent(&self) -> Vec<FileChange> {
        let open = |f: &&FileChange| !looks_secret(&f.path);
        self.files.iter().filter(open).cloned().collect()
    }

    /// Whether these are still the changes the plan is about.
    pub fn same_files(&self, work: &WorkingChanges) -> bool {
        paths(&self.files) == paths(&read::merged(work))
    }
}

fn paths(files: &[FileChange]) -> HashSet<&str> {
    files.iter().map(|f| f.path.as_str()).collect()
}

/// The plan in an answer. Whatever does not add up is put right: a file
/// goes only where it is named first, one that is not named stays
/// uncommitted, and a name that is taken gets a number. `None` when there
/// is no commit in it.
pub fn parse(answer: &str, at: Place) -> Option<Plan> {
    let json = answer.get(answer.find('{')?..=answer.rfind('}')?)?;
    let v: Value = serde_json::from_str(json).ok()?;
    let sent = at.sent();
    let mut used = HashSet::new();
    let mut names: HashSet<String> = at.taken.iter().cloned().collect();
    let mut branches: Vec<PlanBranch> = Vec::new();
    for b in v["branches"].as_array()? {
        let mut commits = Vec::new();
        for c in b["commits"].as_array().into_iter().flatten() {
            let word = |key: &str| c[key].as_str().unwrap_or_default().trim().to_string();
            let summary = word("summary")
                .lines()
                .next()
                .unwrap_or_default()
                .to_string();
            if summary.is_empty() {
                continue;
            }
            let numbers = c["files"].as_array().into_iter().flatten();
            let files: Vec<FileChange> = numbers
                .filter_map(|n| n.as_u64()?.checked_sub(1))
                .filter_map(|n| sent.get(n as usize))
                .filter(|f| used.insert(f.path.clone()))
                .cloned()
                .collect();
            if !files.is_empty() {
                let body = word("description");
                commits.push(PlanCommit {
                    summary,
                    body,
                    files,
                });
            }
        }
        if commits.is_empty() {
            continue;
        }
        let name = b["name"].as_str().map(|n| n.trim().replace(' ', "-"));
        // Never the current branch by mistake.
        let name = name.filter(|n| *n != at.branch).map(|n| {
            let valid = write::valid_ref_name(&n);
            if valid { n } else { "changes".to_string() }
        });
        let known = |k: &String| at.cards.title(k).is_some() || at.key.as_ref() == Some(k);
        let asked = b["card"].as_str().map(|k| k.trim().to_uppercase());
        // Work for the current branch's card goes on in it, not in a second
        // branch for the same card.
        let name = name.filter(|_| at.on_main || asked.is_none() || asked != at.key);
        let key = match &name {
            None => at.key.clone(),
            Some(_) => asked,
        };
        let key = key.filter(known);
        let name = name.map(|n| {
            let n = match &key {
                Some(key) if at.cards.on => at.cards.branch(&n, key, at.cards.title(key)),
                _ => n,
            };
            free_name(&n, &names)
        });
        names.extend(name.clone());
        if let Some(key) = &key {
            for c in &mut commits {
                c.summary = at.style.put(&c.summary, key);
            }
        }
        let offer = name.as_ref().filter(|_| key.is_none());
        let offer = offer.and_then(|name| {
            // The AI may forget it: the branch's first commit says enough.
            let first = &commits[0];
            let mut offer = offer_in(&b["new_card"], name, &at.cards)?;
            if offer.title.is_empty() {
                offer.title = first.summary.clone();
                offer.description = first.body.clone();
            }
            let others = branches.iter().filter_map(|b| b.offer.as_ref());
            let before = others.filter(|o| o.project == offer.project).count();
            offer.key = at.cards.next_key(&offer.project, before as u64);
            Some(offer)
        });
        match branches.iter_mut().find(|b| b.name.is_none()) {
            Some(here) if name.is_none() => here.commits.extend(commits),
            _ => branches.push(PlanBranch {
                name,
                commits,
                key,
                offer,
            }),
        }
    }
    if branches.is_empty() {
        return None;
    }
    let left = at.files.iter().filter(|f| !used.contains(&f.path));
    let mut plan = Plan {
        left: left.cloned().collect(),
        branches,
        at,
    };
    // Every branch of a folder with a Jira is named after a card. Not when
    // it does not answer: it would not make them either.
    if !plan.at.cards.failed {
        for b in 0..plan.branches.len() {
            plan.want_card(b, true);
        }
    }
    Some(plan)
}

/// The card proposed for a branch without one.
fn offer_in(v: &Value, branch: &str, cards: &Cards) -> Option<Offer> {
    let word = |key: &str| v[key].as_str().unwrap_or_default().trim().to_string();
    let title = word("title").lines().next().unwrap_or_default().to_string();
    let project = word("project").to_uppercase();
    let project = cards.projects.iter().find(|p| **p == project);
    Some(Offer {
        project: project.or(cards.projects.first())?.clone(),
        title,
        description: word("description"),
        wanted: false,
        key: String::new(),
        plain: branch.to_string(),
    })
}

fn free_name(name: &str, taken: &HashSet<String>) -> String {
    // On some systems names that differ only in case are the same.
    let is_taken = |n: &str| taken.iter().any(|t| t.eq_ignore_ascii_case(n));
    let mut free = name.to_string();
    let mut n = 2;
    while is_taken(&free) {
        free = format!("{name}-{n}");
        n += 1;
    }
    free
}

/// Why a plan cannot be carried out as it is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wrong {
    /// A name that is not valid, or taken.
    Branch,
    /// A commit without a summary.
    Summary,
    /// A card to make without a title.
    Card,
}

impl Plan {
    pub fn commits(&self) -> usize {
        self.branches.iter().map(|b| b.commits.len()).sum()
    }

    pub fn new_branches(&self) -> usize {
        self.branches.iter().filter(|b| b.name.is_some()).count()
    }

    /// Commits would go straight into the main branch.
    pub fn writes_main(&self) -> bool {
        self.at.on_main && self.branches.iter().any(|b| b.name.is_none())
    }

    pub fn wrong(&self) -> Option<Wrong> {
        let mut names: Vec<&str> = self.at.taken.iter().map(String::as_str).collect();
        for b in &self.branches {
            if let Some(name) = b.name.as_deref() {
                if !write::valid_ref_name(name)
                    || names.iter().any(|n| n.eq_ignore_ascii_case(name))
                {
                    return Some(Wrong::Branch);
                }
                names.push(name);
            }
            let card = b.offer.as_ref().filter(|o| o.wanted);
            if card.is_some_and(|o| o.title.trim().is_empty()) {
                return Some(Wrong::Card);
            }
            if b.commits.iter().any(|c| c.summary.trim().is_empty()) {
                return Some(Wrong::Summary);
            }
        }
        None
    }

    /// The branch the person ends on: the new one when it is the only one,
    /// or else the one they are on.
    pub fn ends_on(&self) -> &str {
        match self.branches.as_slice() {
            [only] => only.name.as_deref().unwrap_or(&self.at.branch),
            _ => &self.at.branch,
        }
    }

    /// Makes the card proposed for a branch, or not: its name and its
    /// commits carry the key only if so.
    pub fn want_card(&mut self, b: usize, wanted: bool) {
        let Some(branch) = self.branches.get_mut(b) else {
            return;
        };
        let Some(offer) = branch.offer.as_mut().filter(|o| o.wanted != wanted) else {
            return;
        };
        offer.wanted = wanted;
        let key = offer.key.clone();
        if wanted {
            // With what the person wrote by now, to come back to it.
            offer.plain = branch.name.clone().unwrap_or_default();
            let name = (self.at.cards).branch(&offer.plain, &key, Some(&offer.title));
            branch.name = Some(name);
        } else {
            branch.name = Some(offer.plain.clone());
        }
        for c in &mut branch.commits {
            c.summary = match wanted {
                true => self.at.style.put(&c.summary, &key),
                false => self.at.style.take(&c.summary, &key),
            };
        }
    }

    /// The cards to make.
    pub fn new_cards(&self) -> usize {
        let wanted = |b: &&PlanBranch| b.offer.as_ref().is_some_and(|o| o.wanted);
        self.branches.iter().filter(wanted).count()
    }

    /// Every commit in the current branch, with its card if it has one.
    pub fn in_one_branch(&self) -> Self {
        let mut plan = self.clone();
        for b in 0..plan.branches.len() {
            plan.want_card(b, false);
        }
        let mut commits = Vec::new();
        for b in plan.branches {
            for mut c in b.commits {
                if let Some(here) = &self.at.key {
                    if let Some(key) = &b.key {
                        c.summary = self.at.style.take(&c.summary, key);
                    }
                    c.summary = self.at.style.put(&c.summary, here);
                }
                commits.push(c);
            }
        }
        Self {
            branches: vec![PlanBranch {
                commits,
                key: self.at.key.clone(),
                ..PlanBranch::default()
            }],
            ..self.clone()
        }
    }

    /// One commit with everything, in the current branch.
    pub fn in_one_commit(&self) -> Self {
        let mut plan = self.in_one_branch();
        let commits = &mut plan.branches[0].commits;
        if commits.len() > 1 {
            let all = std::mem::take(commits);
            let list: Vec<String> = all.iter().map(|c| format!("- {}", c.summary)).collect();
            commits.push(PlanCommit {
                summary: all[0].summary.clone(),
                body: list.join("\n"),
                files: all.into_iter().flat_map(|c| c.files).collect(),
            });
        }
        plan
    }

    /// Takes a file to another commit (branch and commit, by position), or
    /// out of them all. A commit or branch left empty goes.
    pub fn move_file(&mut self, path: &str, to: Option<(usize, usize)>) {
        let mut file = None;
        let lists = self.branches.iter_mut().flat_map(|b| &mut b.commits);
        let lists = lists.map(|c| &mut c.files);
        for list in lists.chain([&mut self.left]) {
            if let Some(i) = list.iter().position(|f| f.path == path) {
                file = Some(list.remove(i));
            }
        }
        let Some(file) = file else { return };
        let to = to.and_then(|(b, c)| self.branches.get_mut(b)?.commits.get_mut(c));
        match to {
            Some(commit) => commit.files.push(file),
            None => self.left.push(file),
        }
        for b in &mut self.branches {
            b.commits.retain(|c| !c.files.is_empty());
        }
        self.branches.retain(|b| !b.commits.is_empty());
    }

    /// The repository as it would be, for the graph: the latest commits
    /// with the planned ones on top. The second value is how many are new.
    pub fn preview(&self, snap: &RepoSnapshot, now: u64) -> (RepoSnapshot, usize) {
        /// Commits kept under the current one, and at least in all.
        const UNDER: usize = 30;
        const LEAST: usize = 60;
        let head = snap.commits.iter().position(|c| c.id == self.at.head);
        let end = (head.unwrap_or(0) + UNDER)
            .max(LEAST)
            .min(snap.commits.len());
        let mut out = RepoSnapshot {
            summary: snap.summary.clone(),
            commits: Vec::new(),
            refs: snap.refs.clone(),
            ..RepoSnapshot::default()
        };
        let mut new = Vec::new();
        for (b, branch) in self.branches.iter().enumerate() {
            let mut parent = self.at.head.clone();
            for (c, commit) in branch.commits.iter().enumerate() {
                let id = format!("new-{b}-{c}");
                new.push(Commit {
                    id: id.clone(),
                    parents: vec![std::mem::replace(&mut parent, id)],
                    subject: commit.summary.clone(),
                    time: now,
                    ..Commit::default()
                });
            }
            match &branch.name {
                Some(name) => out.refs.push(Ref {
                    name: name.clone(),
                    kind: RefKind::Local,
                    target: parent,
                }),
                None => {
                    let here = |r: &&mut Ref| r.kind == RefKind::Local && r.name == self.at.branch;
                    if let Some(r) = out.refs.iter_mut().find(here) {
                        r.target = parent.clone();
                    }
                    out.summary.head = Some(parent);
                }
            }
        }
        let count = new.len();
        // Newest first: children before their parents.
        out.commits = new.into_iter().rev().collect();
        out.commits.extend_from_slice(&snap.commits[..end]);
        (out, count)
    }

    /// Makes the cards the person wants, and the branches and commits.
    /// `make` creates a card and gives its key, or says why not.
    pub fn apply(
        &self,
        repo: &Path,
        make: impl Fn(&Offer) -> Result<String, String>,
    ) -> Result<Done, Stopped> {
        let stop = |error: Error| Stopped::Failed {
            error,
            commits: 0,
            cards: Vec::new(),
        };
        let same = place(repo).map_err(stop)?;
        let same = same.is_some_and(|now| {
            now.branch == self.at.branch
                && now.head == self.at.head
                && paths(&now.files) == paths(&self.at.files)
        });
        if !same {
            return Err(Stopped::Moved);
        }
        // Before anything is written here: they are in the names.
        let mut branches = self.branches.clone();
        let mut cards = Vec::new();
        for b in &mut branches {
            let Some(offer) = b.offer.as_ref().filter(|o| o.wanted) else {
                continue;
            };
            let key = match make(offer) {
                Ok(key) => key,
                Err(error) => return Err(Stopped::Card { error, cards }),
            };
            let old = offer.key.clone();
            b.name = b.name.as_ref().map(|n| n.replace(&old, &key));
            for c in &mut b.commits {
                c.summary = c.summary.replace(&old, &key);
            }
            cards.push(key);
        }
        let stop = |error: Error| Stopped::Failed {
            error,
            commits: 0,
            cards: cards.clone(),
        };
        let work = read::working(repo).map_err(stop)?;
        write::unstage(repo, &work.staged).map_err(stop)?;
        let mut commits = 0;
        let mut names = Vec::new();
        let mut result = Ok(());
        for branch in &branches {
            result = self.branch(repo, branch, &mut commits);
            if result.is_err() {
                break;
            }
            names.extend(branch.name.clone());
        }
        let now = sync::current_branch(repo).unwrap_or_default();
        let end = match &result {
            Ok(()) => match branches.as_slice() {
                [only] => only.name.as_deref().unwrap_or(&self.at.branch),
                _ => &self.at.branch,
            },
            Err(_) => &self.at.branch,
        };
        if now != end {
            let back = write::switch_branch(repo, end);
            // One with nothing in it is not worth leaving. Without force:
            // git keeps it if it has something.
            if result.is_err() && back.is_ok() && !names.contains(&now) {
                let tip = write::run(repo, &["rev-parse", &format!("refs/heads/{now}")]);
                if tip.is_ok_and(|t| t.trim() == self.at.head) {
                    let _ = write::delete_branch(repo, &now, false);
                }
            }
            result = result.and(back);
        }
        match result {
            Ok(()) => Ok(Done {
                branches: names.len(),
                commits,
                on: end.to_string(),
                cards,
            }),
            Err(error) => Err(Stopped::Failed {
                error,
                commits,
                cards,
            }),
        }
    }

    fn branch(&self, repo: &Path, branch: &PlanBranch, commits: &mut usize) -> Result<(), Error> {
        match &branch.name {
            // What is committed by now is in its own branch and leaves the
            // folder here; the rest comes along.
            Some(name) => write::create_branch(repo, name, Some(&self.at.head), true)?,
            None if sync::current_branch(repo).as_deref() != Some(&self.at.branch) => {
                write::switch_branch(repo, &self.at.branch)?
            }
            None => {}
        }
        for c in &branch.commits {
            let body = c.body.trim();
            let message = match body {
                "" => c.summary.trim().to_string(),
                _ => format!("{}\n\n{body}", c.summary.trim()),
            };
            let made = write::stage(repo, &c.files)
                .and_then(|()| write::commit(repo, &message, false).map(drop));
            if let Err(e) = made {
                let _ = write::unstage(repo, &c.files);
                return Err(e);
            }
            *commits += 1;
        }
        Ok(())
    }
}

pub struct Done {
    pub branches: usize,
    pub commits: usize,
    /// The branch the person is on now.
    pub on: String,
    /// The keys of the cards made.
    pub cards: Vec<String>,
}

#[derive(Debug)]
pub enum Stopped {
    /// The repository is not as it was when the plan was made.
    Moved,
    /// Jira said no; `cards` were made before that, and nothing else.
    Card { error: String, cards: Vec<String> },
    /// Git said no; `commits` and `cards` were made before that.
    Failed {
        error: Error,
        commits: usize,
        cards: Vec<String>,
    },
}

#[cfg(test)]
#[path = "organize_tests.rs"]
mod tests;
