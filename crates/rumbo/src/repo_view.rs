//! One repository: branches and changes on the left, the graph in the
//! middle, details on the right.

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::resizable::{ResizableState, h_resizable, resizable_panel};
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, IconName, Sizable as _, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::{ContextMenuExt as _, PopupMenu, PopupMenuItem};
use rumbo_core::forge::RemoteUrl;
use rumbo_core::merge::InProgress;
use rumbo_core::problem::Problem;
use rumbo_core::rewrite::ResetMode;
use rumbo_core::stash::Stash;
use rumbo_core::sync::PullMode;
use rumbo_core::watch::{Changes, RepoWatcher};
use rumbo_core::{
    Error, FileChange, Ref, RefKind, RepoSnapshot, RepoSummary, WorkingChanges, branch_name,
};
use rumbo_graph::labels::labels_at;
use rumbo_graph::{Graph, Item, Options, Slot, branch_of};

use crate::actions::*;
use crate::changes::{ChangesEvent, ChangesPanel};
use crate::compare::{CompareEvent, ComparePanel};
use crate::conflicts::{ConflictsEvent, ConflictsPanel, Pick, operation_key};
use crate::detail::{DetailEvent, DetailPanel};
use crate::file_history::{HistoryEvent, HistoryPanel};
use crate::graph_paint::{self, CommitPaint, ROW_HEIGHT, graph_width};
use crate::ops::{Choice, FormSpec, NameForm, choose, confirm, notify_ok, show_error, spawn_op};
use crate::palette::{Mode as PaletteMode, Palette, PaletteEvent};
use crate::pr_panel::{PrEvent, PrPanel};
use crate::run_panel::{RunEvent, RunPanel};
use crate::smooth::SmoothScroll as _;
use crate::split_panel::{SplitEvent, SplitPanel};
use crate::state::{i18n, log_timing, settings, t, ta, update_settings};
use crate::theme::{author_color, initials, pending, slot_color};

#[path = "account_menu.rs"]
pub mod account_menu;
#[path = "branch_col.rs"]
mod branch_col;
#[path = "graph_cols.rs"]
mod graph_cols;
#[path = "left_rail.rs"]
mod left_rail;
#[path = "pr_merge.rs"]
mod pr_merge;
#[path = "pr_ops.rs"]
mod pr_ops;
#[path = "repo_ops.rs"]
mod repo_ops;
#[path = "rewrite_ops.rs"]
mod rewrite_ops;
#[path = "run_ops.rs"]
mod run_ops;
#[path = "section_table.rs"]
mod section_table;
#[path = "split_ops.rs"]
mod split_ops;
#[path = "task_ops.rs"]
mod task_ops;
#[path = "toolbar.rs"]
mod toolbar;

/// Search results shown at most.
const MAX_MATCHES: usize = 5_000;

struct Loaded {
    snap: Arc<RepoSnapshot>,
    graph: Arc<Graph>,
    /// Branches to list first (see [`recent_branches`]).
    recent: Vec<usize>,
    /// The commits the branches and tags point to, by id.
    tips: HashMap<String, u32>,
}

/// Branches the left column always shows (the current one among them);
/// the rest wait behind "+N".
const RECENT_BRANCHES: usize = 3;

/// The branches to list first, as indexes into the snapshot's refs, the
/// one whose commit is newest first: every local branch, and the remote
/// branches that have no local one of the same name (a remote copy of a
/// local branch is not listed twice).
fn recent_branches(snap: &RepoSnapshot) -> Vec<usize> {
    let locals: HashSet<&str> = snap
        .refs
        .iter()
        .filter(|r| r.kind == RefKind::Local)
        .map(|r| r.name.as_str())
        .collect();
    let picked: Vec<usize> = snap
        .refs
        .iter()
        .enumerate()
        .filter(|(_, r)| match r.kind {
            RefKind::Local => true,
            // `origin` alone or `origin/HEAD` is the remote's default
            // pointer, not a branch.
            RefKind::Remote => {
                r.name.contains('/')
                    && !r.name.ends_with("/HEAD")
                    && branch_of(r).is_some_and(|b| !locals.contains(b))
            }
            RefKind::Tag => false,
        })
        .map(|(i, _)| i)
        .collect();
    let mut time: HashMap<&str, u64> = picked
        .iter()
        .map(|&i| (snap.refs[i].target.as_str(), 0))
        .collect();
    let mut left = time.len();
    for c in &snap.commits {
        if left == 0 {
            break;
        }
        if let Some(t) = time.get_mut(c.id.as_str())
            && *t == 0
        {
            *t = c.time;
            left -= 1;
        }
    }
    let when = |i: usize| time.get(snap.refs[i].target.as_str()).copied().unwrap_or(0);
    let mut sorted = picked.clone();
    sorted.sort_by(|&a, &b| {
        when(b)
            .cmp(&when(a))
            .then_with(|| snap.refs[a].name.cmp(&snap.refs[b].name))
    });
    sorted
}

/// Read along with the snapshot: things `gix` does not cover.
#[derive(Default)]
struct Extra {
    stashes: Vec<Stash>,
    op: Option<InProgress>,
    /// Remote names and their hosts (empty for a folder on this computer).
    remotes: Vec<(String, String)>,
    /// `owner/name` when a remote is on github.com (for authors' pictures).
    github_repo: Option<String>,
    home: Option<RemoteUrl>,
}

/// A long git operation running (fetch, pull, push...).
pub struct Busy {
    label: String,
    /// git's last progress line.
    progress: Arc<Mutex<String>>,
}

/// What a branch picked in the palette is for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Purpose {
    Switch,
    Merge,
    Rebase,
    Compare,
}

#[derive(Clone, PartialEq, Eq, Debug)]
enum Sel {
    Uncommitted,
    Commit(u32),
    Fold(usize),
}

#[derive(Clone, PartialEq, Eq, Debug)]
enum ListItem {
    Uncommitted,
    Row(usize),
    Fold(Range<usize>),
    /// A search result: a commit index.
    Match(u32),
}

enum Status {
    Idle,
    Loading,
    Ready,
    Failed(String),
}

/// What the right panel shows.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Right {
    Detail,
    Changes,
    Conflicts,
    Compare,
    History,
    PullRequest,
    Run,
    /// A plan of branches and commits, drawn in the middle meanwhile.
    Split,
}

/// Left column sections, in order.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Section {
    Changes = 0,
    Branches = 1,
    PullRequests = 2,
    Stash = 3,
    Tags = 4,
    /// Shown (after the pull requests) only with a Jira account connected.
    Tasks = 5,
    /// GitHub Actions, under the tags.
    Actions = 6,
}

/// Whether the stash and the tags are unfolded, in every repository: they
/// start folded each time Rumbo opens and stay as the person leaves them
/// until it closes.
#[derive(Clone, Copy, Default)]
struct Unfolded {
    stash: bool,
    tags: bool,
}

impl Global for Unfolded {}

pub struct RepoView {
    pub path: PathBuf,
    focus: FocusHandle,
    status: Status,
    loaded: Option<Rc<Loaded>>,
    changes: Rc<Vec<FileChange>>,
    work: Rc<WorkingChanges>,
    items: Rc<Vec<ListItem>>,
    expanded: HashSet<usize>,
    /// The left column lists every branch, not only the newest ones.
    all_branches: bool,
    selected: Option<Sel>,
    scroll: UniformListScrollHandle,
    search: Entity<InputState>,
    query: String,
    branch_filter: Entity<InputState>,
    filter: String,
    /// Unfolded sections; the stash and the tags are in [`Unfolded`].
    open: [bool; 7],
    /// The section shown as a table in the middle, instead of the graph.
    table: Option<Section>,
    table_filter: Entity<InputState>,
    /// Its width on the last frame.
    table_width: f32,
    table_scroll: UniformListScrollHandle,
    detail: Entity<DetailPanel>,
    changes_panel: Entity<ChangesPanel>,
    split_panel: Entity<SplitPanel>,
    /// The plan in `split_panel`, drawn; `None` without one.
    preview: Option<Rc<split_ops::Preview>>,
    split_scroll: UniformListScrollHandle,
    conflicts_panel: Entity<ConflictsPanel>,
    compare_panel: Entity<ComparePanel>,
    history_panel: Entity<HistoryPanel>,
    pr_panel: Entity<PrPanel>,
    /// The pull request section: list, filter and forge.
    prs: pr_ops::Prs,
    run_panel: Entity<RunPanel>,
    runs: run_ops::Runs,
    /// The task section: the person's Jira cards.
    tasks: task_ops::Tasks,
    /// Who else wants to know when the card being deleted is gone.
    after_task_delete: Option<crate::task_delete::Done>,
    right: Right,
    busy: Option<Busy>,
    stashes: Rc<Vec<Stash>>,
    /// The stash shown in the right panel.
    selected_stash: Option<usize>,
    /// Commits marked with Ctrl or Shift + click (ids), to join them.
    marked: Vec<String>,
    /// Where a Shift + click range starts.
    mark_anchor: Option<String>,
    /// A merge, rebase... stopped half way.
    op_state: Option<InProgress>,
    /// Files with unresolved conflicts.
    conflicted: Vec<String>,
    purpose: Purpose,
    panel_open: bool,
    /// The right panel covers the whole view, to read diffs large.
    diff_big: bool,
    palette: Option<Entity<Palette>>,
    _palette_sub: Option<Subscription>,
    resizable: Entity<ResizableState>,
    /// Width of the branch column while its edge is dragged; else the
    /// settings have it.
    labels_drag: Option<f32>,
    left_scroll: ScrollHandle,
    /// The section being brought into view.
    left_anchor: Option<(Section, ScrollAnchor)>,
    /// The mouse is on the column's edge: the arrow to fold it shows.
    left_edge: bool,
    /// Remote names and hosts, for the branch column's tooltips.
    remotes: Rc<Vec<(String, String)>>,
    /// Authors' pictures by email (lower case), when connected to GitHub.
    avatars: Rc<HashMap<String, PathBuf>>,
    /// The pictures were already looked for in this tab.
    avatars_asked: bool,
    /// The repository's page on its forge, from its remotes.
    home: Option<RemoteUrl>,
    /// The picture of its owner on GitHub, once downloaded, and whose it is.
    owner_picture: Option<PathBuf>,
    owner_asked: Option<String>,
    /// Who can commit here (see `account_menu`).
    accounts: account_menu::Accounts,
    /// A menu open at a point (after a drop, or a "+N").
    popup: Option<branch_col::Popup>,
    /// Commits whose other branch labels are shown stacked under the
    /// main one (their arrow was pressed).
    expanded_labels: HashSet<String>,
    watcher: Option<RepoWatcher>,
    generation: u64,
    /// The repository is being read (see [`Self::reload`]).
    reading: bool,
    /// Counts the reads of the uncommitted changes: only the last counts.
    changes_generation: u64,
    reload_again: bool,
    placeholder_lang: Option<rumbo_i18n::Lang>,
    timing: Option<Instant>,
    _subscriptions: Vec<Subscription>,
}

fn text_matches(commit: &rumbo_core::Commit, query: &str) -> bool {
    commit.id.starts_with(query)
        || commit.subject.to_lowercase().contains(query)
        || commit.author.to_lowercase().contains(query)
}

impl RepoView {
    pub fn new(path: PathBuf, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx));
        let branch_filter = cx.new(|cx| InputState::new(window, cx));
        let table_filter = cx.new(|cx| InputState::new(window, cx));
        let detail = cx.new(|cx| DetailPanel::new(path.clone(), cx));
        let changes_panel = cx.new(|cx| ChangesPanel::new(path.clone(), window, cx));
        let conflicts_panel = cx.new(|_| ConflictsPanel::new(path.clone()));
        let compare_panel = cx.new(|cx| ComparePanel::new(path.clone(), cx));
        let history_panel = cx.new(|cx| HistoryPanel::new(path.clone(), cx));
        let pr_panel = cx.new(|cx| PrPanel::new(path.clone(), window, cx));
        let run_panel = cx.new(|_| RunPanel::new(path.clone()));
        let split_panel = cx.new(|_| SplitPanel::new());
        let subscriptions = vec![
            cx.subscribe_in(&search, window, |this, input, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) {
                    this.query = input.read(cx).value().trim().to_lowercase();
                    // The results show in the graph's place.
                    if !this.query.is_empty() {
                        this.table = None;
                    }
                    this.rebuild_items();
                    this.scroll.scroll_to_item(0, ScrollStrategy::Top);
                    cx.notify();
                }
            }),
            cx.subscribe_in(
                &branch_filter,
                window,
                |this, input, event: &InputEvent, _, cx| {
                    if matches!(event, InputEvent::Change) {
                        this.filter = input.read(cx).value().trim().to_lowercase();
                        cx.notify();
                    }
                },
            ),
            cx.subscribe(&table_filter, |this, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    this.table_scroll.scroll_to_item(0, ScrollStrategy::Top);
                    cx.notify();
                }
            }),
            cx.subscribe(&detail, |this, _, event: &DetailEvent, cx| match event {
                DetailEvent::Close => this.close_panel(cx),
                DetailEvent::History(path) => this.show_history(path.clone(), cx),
            }),
            cx.subscribe_in(
                &conflicts_panel,
                window,
                |this, _, event: &ConflictsEvent, window, cx| match event {
                    ConflictsEvent::Close => this.close_panel(cx),
                    ConflictsEvent::Changed => this.reload(cx),
                    ConflictsEvent::Continue => this.continue_operation(window, cx),
                    ConflictsEvent::Abort => this.abort_operation(window, cx),
                },
            ),
            cx.subscribe(
                &compare_panel,
                |this, _, event: &CompareEvent, cx| match event {
                    CompareEvent::Close => this.close_panel(cx),
                    CompareEvent::Reveal(id) => {
                        let id = id.clone();
                        this.reveal_commit(&id, cx)
                    }
                },
            ),
            cx.subscribe(
                &history_panel,
                |this, _, event: &HistoryEvent, cx| match event {
                    HistoryEvent::Close => this.close_panel(cx),
                    HistoryEvent::Reveal(id) => {
                        let id = id.clone();
                        this.reveal_commit(&id, cx)
                    }
                },
            ),
            cx.subscribe_in(
                &run_panel,
                window,
                |this, _, event: &RunEvent, window, cx| this.on_run_event(event, window, cx),
            ),
            cx.subscribe_in(
                &pr_panel,
                window,
                |this, _, event: &PrEvent, window, cx| match event {
                    PrEvent::Close => this.close_panel(cx),
                    PrEvent::Reveal(id) => {
                        let id = id.clone();
                        this.reveal_commit(&id, cx)
                    }
                    PrEvent::Checkout(n) => this.checkout_pr(*n, window, cx),
                    PrEvent::Act(action) => this.act_on_pr(action.clone(), window, cx),
                    PrEvent::Read => this.pr_was_read(cx),
                    PrEvent::Merge => this.merge_pr(window, cx),
                    PrEvent::Edit => this.edit_pr(window, cx),
                    PrEvent::DeleteBranch => this.delete_pr_branch(window, cx),
                    PrEvent::Rerun(runs) => this.rerun_checks(runs.clone(), window, cx),
                },
            ),
            cx.subscribe_in(
                &changes_panel,
                window,
                |this, _, event: &ChangesEvent, w, cx| this.on_changes_event(event, w, cx),
            ),
            cx.subscribe_in(
                &split_panel,
                window,
                |this, _, event: &SplitEvent, w, cx| this.on_split_event(event, w, cx),
            ),
            cx.observe_global::<account_menu::Connected>(|this, cx| this.ask_accounts(true, cx)),
        ];
        Self {
            path,
            focus: cx.focus_handle(),
            status: Status::Idle,
            loaded: None,
            changes: Rc::new(Vec::new()),
            work: Rc::new(WorkingChanges::default()),
            items: Rc::new(Vec::new()),
            expanded: HashSet::new(),
            all_branches: false,
            selected: None,
            scroll: UniformListScrollHandle::new(),
            search,
            query: String::new(),
            branch_filter,
            filter: String::new(),
            open: [true, true, false, false, false, false, false],
            table: None,
            table_filter,
            table_width: 0.0,
            table_scroll: UniformListScrollHandle::new(),
            detail,
            changes_panel,
            split_panel,
            preview: None,
            split_scroll: UniformListScrollHandle::new(),
            conflicts_panel,
            compare_panel,
            history_panel,
            pr_panel,
            prs: pr_ops::Prs::default(),
            run_panel,
            runs: run_ops::Runs::default(),
            tasks: task_ops::Tasks::default(),
            after_task_delete: None,
            right: Right::Detail,
            busy: None,
            stashes: Rc::new(Vec::new()),
            selected_stash: None,
            marked: Vec::new(),
            mark_anchor: None,
            op_state: None,
            conflicted: Vec::new(),
            purpose: Purpose::Switch,
            panel_open: false,
            diff_big: false,
            palette: None,
            _palette_sub: None,
            resizable: cx.new(|_| ResizableState::default()),
            labels_drag: None,
            left_scroll: ScrollHandle::new(),
            left_anchor: None,
            left_edge: false,
            remotes: Rc::new(Vec::new()),
            avatars: Rc::new(HashMap::new()),
            avatars_asked: false,
            home: None,
            owner_picture: None,
            owner_asked: None,
            accounts: Default::default(),
            popup: None,
            expanded_labels: HashSet::new(),
            watcher: None,
            generation: 0,
            reading: false,
            changes_generation: 0,
            reload_again: false,
            placeholder_lang: None,
            timing: None,
            _subscriptions: subscriptions,
        }
    }

    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.focus, cx);
    }

    pub fn name(&self) -> String {
        self.loaded
            .as_ref()
            .map(|l| l.snap.summary.name.clone())
            .or_else(|| {
                self.path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
            })
            .unwrap_or_default()
    }

    /// A file edited in the changes panel and not saved, if any.
    pub fn unsaved(&self, cx: &App) -> Option<String> {
        self.changes_panel.read(cx).dirty_path()
    }

    /// The summary, once read.
    pub fn summary(&self) -> Option<&RepoSummary> {
        self.loaded.as_ref().map(|l| &l.snap.summary)
    }

    /// Starts reading the repository if that has not happened yet.
    pub fn ensure_loaded(&mut self, cx: &mut Context<Self>) {
        if matches!(self.status, Status::Idle) {
            self.reload(cx);
        }
    }

    /// Reads everything again in the background.
    pub fn reload(&mut self, cx: &mut Context<Self>) {
        if matches!(self.status, Status::Loading) {
            self.reload_again = true;
            return;
        }
        if self.loaded.is_none() {
            self.status = Status::Loading;
        }
        self.generation += 1;
        self.reading = true;
        let generation = self.generation;
        let path = self.path.clone();
        let options = Options {
            // Everyone's branches: the ones on a remote show too.
            show_all: true,
            colors: settings(cx).colors_of(&self.path),
        };
        let started = Instant::now();
        if self.timing.is_none() {
            self.timing = Some(started);
        }
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let snap = rumbo_core::read::load(&path)?;
                    let read = started.elapsed();
                    let graph = Graph::new(&snap, &options);
                    crate::editors::find();
                    let remotes = rumbo_core::forge::git_remotes(&snap.summary.path);
                    let github_repo = remotes
                        .iter()
                        .find_map(|r| rumbo_core::avatars::github_repo(&r.url));
                    let home = crate::open_in::home_in(&remotes);
                    let extra = Extra {
                        github_repo,
                        home,
                        stashes: rumbo_core::stash::list(&snap.summary.path).unwrap_or_default(),
                        op: rumbo_core::merge::in_progress(&snap.summary.git_dir),
                        remotes: remotes
                            .into_iter()
                            .map(|r| {
                                let host = rumbo_core::forge::parse_remote_url(&r.url)
                                    .map(|u| u.host)
                                    .unwrap_or_default();
                                (r.name, host)
                            })
                            .collect(),
                    };
                    Ok::<_, Error>((snap, graph, extra, read, started.elapsed()))
                })
                .await;
            this.update(cx, |this, cx| {
                if this.generation != generation {
                    return;
                }
                this.reading = false;
                match result {
                    Ok((snap, graph, extra, read, total)) => {
                        log_timing(&format!(
                            "{}: read {} commits in {:.0} ms, read + layout {:.0} ms",
                            snap.summary.name,
                            snap.commits.len(),
                            read.as_secs_f64() * 1000.0,
                            total.as_secs_f64() * 1000.0
                        ));
                        this.stashes = Rc::new(extra.stashes);
                        if this.selected_stash.is_some_and(|i| i >= this.stashes.len()) {
                            this.selected_stash = None;
                        }
                        this.op_state = extra.op;
                        this.remotes = Rc::new(extra.remotes);
                        this.set_home(extra.home, cx);
                        let snap = Arc::new(snap);
                        if let Some(repo) = extra.github_repo
                            && !this.avatars_asked
                        {
                            this.avatars_asked = true;
                            this.load_avatars(repo, snap.clone(), cx);
                        }
                        this.apply(snap, graph, cx);
                    }
                    Err(e) => {
                        this.status = Status::Failed(match e {
                            Error::NotARepo => t(cx, "not-a-repo"),
                            other => ta(cx, "read-failed", [("error", other.to_string().into())]),
                        });
                    }
                }
                if std::mem::take(&mut this.reload_again) {
                    this.reload(cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Keeps where the repository lives, and looks for its owner's picture
    /// when it is on github.com and the person is connected.
    fn set_home(&mut self, home: Option<RemoteUrl>, cx: &mut Context<Self>) {
        let owner = home.as_ref().and_then(crate::open_in::github_owner);
        self.home = home;
        self.ask_accounts(false, cx);
        if self.owner_asked == owner {
            return;
        }
        self.owner_asked = owner.clone();
        self.owner_picture = None;
        let Some(url) = owner.as_deref().and_then(rumbo_core::avatars::owner_avatar) else {
            return;
        };
        let connection = crate::github_picker::github_connection(cx);
        let task = cx.background_executor().spawn(async move {
            if connection.await.accounts.is_empty() {
                return None;
            }
            rumbo_core::avatars::cached(&url)
        });
        cx.spawn(async move |this, cx| {
            let file = task.await;
            this.update(cx, |this, cx| {
                if this.owner_asked == owner {
                    this.owner_picture = file;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Looks for the authors' pictures on GitHub, once per tab, in the
    /// background. Nothing happens when the person is not connected.
    fn load_avatars(&mut self, repo: String, snap: Arc<RepoSnapshot>, cx: &mut Context<Self>) {
        let connection = crate::github_picker::github_connection(cx);
        let task = cx.background_executor().spawn(async move {
            let mut found = HashMap::new();
            let connection = connection.await;
            if connection.accounts.is_empty() {
                return found;
            }
            // The account named like the repository's owner first, then
            // whichever can read it.
            let urls = rumbo_core::avatars::repo_avatars_any(&connection, &repo);
            let mut seen = HashSet::new();
            // The latest commits are the ones on screen first.
            for commit in snap.commits.iter().take(5_000) {
                let email = commit.email.trim().to_lowercase();
                if email.is_empty() || !seen.insert(email.clone()) {
                    continue;
                }
                let url = urls
                    .get(&email)
                    .cloned()
                    .or_else(|| rumbo_core::avatars::noreply_avatar(&email));
                if let Some(file) = url.and_then(|u| rumbo_core::avatars::cached(&u)) {
                    found.insert(email, file);
                }
            }
            found
        });
        cx.spawn(async move |this, cx| {
            let found = task.await;
            if !found.is_empty() {
                this.update(cx, |this, cx| {
                    this.avatars = Rc::new(found);
                    cx.notify();
                })
                .ok();
            }
        })
        .detach();
    }

    fn selected_id(&self) -> Option<String> {
        let loaded = self.loaded.as_ref()?;
        match &self.selected {
            Some(Sel::Commit(c)) => loaded.snap.commits.get(*c as usize).map(|c| c.id.clone()),
            _ => None,
        }
    }

    fn apply(&mut self, snap: Arc<RepoSnapshot>, graph: Graph, cx: &mut Context<Self>) {
        // The same commit again: a panel open over it (a comparison, a
        // file's history) stays.
        let (right, open) = (self.right, self.panel_open);
        let keep = self.selected_id();
        let path = self.path.clone();
        let colors = graph.colors.clone();
        if settings(cx).colors_of(&path) != colors {
            update_settings(cx, |s| {
                s.set_colors(&path, colors);
            });
        }
        if self.watcher.is_none() {
            self.start_watching(&snap.summary, cx);
        }
        let refs_changed = self
            .loaded
            .as_ref()
            .is_some_and(|l| l.snap.refs != snap.refs);
        if refs_changed && self.panel_open && self.right == Right::Compare {
            self.compare_panel.update(cx, |p, cx| p.refresh(cx));
        }
        let on_remote = |s: &RepoSnapshot| {
            let remote = s.refs.iter().filter(|r| r.kind == RefKind::Remote);
            remote.cloned().collect::<Vec<Ref>>()
        };
        if refs_changed
            && let Some(l) = &self.loaded
            && on_remote(&l.snap) != on_remote(&snap)
        {
            self.remote_moved(cx);
            self.runs_moved(cx);
        }
        self.changes = Rc::new(snap.changes.clone());
        self.work = Rc::new(snap.work.clone());
        let recent = recent_branches(&snap);
        let tips = section_table::tips(&snap);
        self.loaded = Some(Rc::new(Loaded {
            snap,
            graph: Arc::new(graph),
            recent,
            tips,
        }));
        self.status = Status::Ready;
        self.expanded.clear();
        if let Some(Sel::Fold(_)) = self.selected {
            self.selected = None;
        }
        match keep {
            Some(id) => {
                self.select_commit_id(&id, false, cx);
                if right != Right::Detail {
                    self.right = right;
                    self.panel_open = open;
                }
            }
            None => {
                if self.selected.is_some() && !matches!(self.selected, Some(Sel::Uncommitted)) {
                    self.selected = None;
                }
                self.rebuild_items();
            }
        }
        self.update_changes_panel(true, cx);
        self.update_conflicts(cx);
        if self.preview.is_some() {
            self.draw_plan(cx);
        }
    }

    /// Tells the conflicts panel which files are still conflicted.
    fn update_conflicts(&mut self, cx: &mut Context<Self>) {
        let files: Vec<String> = self
            .work
            .unstaged
            .iter()
            .filter(|c| c.kind == rumbo_core::ChangeKind::Conflicted)
            .map(|c| c.path.clone())
            .collect();
        self.conflicted = files.clone();
        let (state, branch) = (self.op_state.clone(), self.current_branch());
        self.conflicts_panel
            .update(cx, |p, cx| p.set_conflicts(files, state, branch, cx));
        if self.right == Right::Conflicts
            && self.panel_open
            && self.op_state.is_none()
            && self.conflicted.is_empty()
        {
            self.panel_open = false;
        }
    }

    /// Whether a merge, rebase... is half way or files are conflicted.
    fn in_conflict(&self) -> bool {
        self.op_state.is_some() || !self.conflicted.is_empty()
    }

    fn has_head(&self) -> bool {
        self.loaded
            .as_ref()
            .is_some_and(|l| l.snap.summary.head.is_some())
    }

    /// `moved`: what the changes are compared with may be another commit.
    fn update_changes_panel(&mut self, moved: bool, cx: &mut Context<Self>) {
        let (work, has_head) = (self.work.clone(), self.has_head());
        self.changes_panel
            .update(cx, |p, cx| p.set_work(work, has_head, moved, cx));
    }

    fn start_watching(&mut self, summary: &RepoSummary, cx: &mut Context<Self>) {
        /// Between reads while the person is in another window: an AI or a
        /// build may be writing without a pause.
        const BEHIND: Duration = Duration::from_millis(1500);
        let (tx, rx) = async_channel::unbounded::<Changes>();
        match rumbo_core::watch::watch(&summary.path, &summary.git_dir, move |c| {
            let _ = tx.try_send(c);
        }) {
            Ok(w) => self.watcher = Some(w),
            Err(e) => {
                eprintln!("rumbo: cannot watch {}: {e}", summary.path.display());
                return;
            }
        }
        cx.spawn(async move |this, cx| {
            // Ends when the watcher is dropped with the view.
            while let Ok(mut changes) = rx.recv().await {
                if cx.update(|cx| cx.active_window().is_none()) {
                    cx.background_executor().timer(BEHIND).await;
                }
                while let Ok(c) = rx.try_recv() {
                    changes.refs |= c.refs;
                    changes.files |= c.files;
                }
                let alive = this
                    .update(cx, |this, cx| {
                        if changes.refs {
                            this.reload(cx);
                        } else if changes.files {
                            this.refresh_changes(cx);
                        }
                    })
                    .is_ok();
                if !alive {
                    break;
                }
            }
        })
        .detach();
    }

    /// Reads only the uncommitted changes again.
    fn refresh_changes(&mut self, cx: &mut Context<Self>) {
        let path = self.path.clone();
        self.changes_generation += 1;
        let generation = self.changes_generation;
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { rumbo_core::read::working(&path) })
                .await;
            this.update(cx, |this, cx| {
                if this.changes_generation != generation {
                    return;
                }
                let Ok(work) = result else {
                    return;
                };
                // The diff on screen may be stale even if the list is not.
                let same = *this.work == work;
                this.work = Rc::new(work);
                this.update_changes_panel(false, cx);
                this.update_conflicts(cx);
                if same {
                    return;
                }
                let changes = rumbo_core::read::merged(&this.work);
                this.changes = Rc::new(changes);
                if this.changes.is_empty() && this.selected == Some(Sel::Uncommitted) {
                    this.selected = None;
                }
                this.rebuild_items();
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn rebuild_items(&mut self) {
        let Some(loaded) = &self.loaded else {
            self.items = Rc::new(Vec::new());
            return;
        };
        let mut items = Vec::new();
        if !self.query.is_empty() {
            items.extend(
                loaded
                    .snap
                    .commits
                    .iter()
                    .enumerate()
                    .filter(|(_, c)| text_matches(c, &self.query))
                    .take(MAX_MATCHES)
                    .map(|(i, _)| ListItem::Match(i as u32)),
            );
        } else {
            if !self.changes.is_empty() {
                items.push(ListItem::Uncommitted);
            }
            items.extend(
                loaded
                    .graph
                    .items(&self.expanded)
                    .into_iter()
                    .map(|item| match item {
                        Item::Row(r) => ListItem::Row(r),
                        Item::Fold(range) => ListItem::Fold(range),
                    }),
            );
        }
        self.items = Rc::new(items);
    }

    fn item_sel(&self, item: &ListItem) -> Option<Sel> {
        let loaded = self.loaded.as_ref()?;
        Some(match item {
            ListItem::Uncommitted => Sel::Uncommitted,
            ListItem::Row(r) => Sel::Commit(loaded.graph.commit_of[*r]),
            ListItem::Fold(range) => Sel::Fold(range.start),
            ListItem::Match(c) => Sel::Commit(*c),
        })
    }

    fn selected_index(&self) -> Option<usize> {
        let sel = self.selected.as_ref()?;
        self.items
            .iter()
            .position(|item| self.item_sel(item).as_ref() == Some(sel))
    }

    fn select(&mut self, sel: Sel, scroll: bool, cx: &mut Context<Self>) {
        let Some(loaded) = self.loaded.clone() else {
            return;
        };
        match &sel {
            Sel::Uncommitted => {
                self.update_changes_panel(true, cx);
                self.right = Right::Changes;
                self.panel_open = true;
            }
            Sel::Commit(c) => {
                if let Some(commit) = loaded.snap.commits.get(*c as usize) {
                    let id = commit.id.clone();
                    self.detail.update(cx, |d, cx| d.show_commit(id, cx));
                    self.right = Right::Detail;
                    self.panel_open = true;
                }
            }
            Sel::Fold(_) => {}
        }
        self.selected = Some(sel);
        self.selected_stash = None;
        if scroll && let Some(i) = self.selected_index() {
            self.scroll.scroll_to_item(i, ScrollStrategy::Center);
        }
        cx.notify();
    }

    fn select_item(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(item) = self.items.get(index).cloned() else {
            return;
        };
        if let ListItem::Fold(range) = &item
            && self.selected == Some(Sel::Fold(range.start))
        {
            self.expand(range.start, cx);
            return;
        }
        if let Some(sel) = self.item_sel(&item) {
            self.select(sel, false, cx);
        }
    }

    /// The id of the commit an item shows, if it is a commit.
    fn item_commit_id(&self, item: &ListItem) -> Option<String> {
        let loaded = self.loaded.as_ref()?;
        let c = match item {
            ListItem::Row(r) => loaded.graph.commit_of[*r],
            ListItem::Match(c) => *c,
            _ => return None,
        };
        loaded.snap.commits.get(c as usize).map(|c| c.id.clone())
    }

    /// Ctrl + click toggles a commit's mark; Shift + click marks every
    /// commit from the last one clicked. The clicked commit also shows in
    /// the details. Returns false when the item is not a commit.
    fn mark_item(&mut self, index: usize, range: bool, cx: &mut Context<Self>) -> bool {
        let Some(id) = self.items.get(index).and_then(|i| self.item_commit_id(i)) else {
            return false;
        };
        // The commit selected before counts as the first mark.
        let selected = self
            .selected_index()
            .and_then(|s| self.items.get(s))
            .and_then(|i| self.item_commit_id(i));
        if self.marked.is_empty()
            && let Some(s) = &selected
        {
            self.marked.push(s.clone());
            self.mark_anchor = Some(s.clone());
        }
        let anchor_at = self.mark_anchor.as_ref().and_then(|a| {
            self.items
                .iter()
                .position(|i| self.item_commit_id(i).as_deref() == Some(a.as_str()))
        });
        match (range, anchor_at) {
            (true, Some(a)) => {
                let (from, to) = (a.min(index), a.max(index));
                self.marked = (from..=to)
                    .filter_map(|k| self.items.get(k).and_then(|i| self.item_commit_id(i)))
                    .collect();
            }
            _ => {
                if let Some(at) = self.marked.iter().position(|m| *m == id) {
                    self.marked.remove(at);
                } else {
                    self.marked.push(id.clone());
                }
                self.mark_anchor = Some(id);
            }
        }
        self.select_item(index, cx);
        true
    }

    fn expand(&mut self, fold_start: usize, cx: &mut Context<Self>) {
        self.expanded.insert(fold_start);
        if let Some(loaded) = &self.loaded {
            self.selected = Some(Sel::Commit(loaded.graph.commit_of[fold_start]));
        }
        self.rebuild_items();
        if let Some(Sel::Commit(c)) = self.selected.clone() {
            self.select(Sel::Commit(c), true, cx);
        }
        cx.notify();
    }

    /// Selects a commit by id, opening its fold if it is in one. With
    /// `scroll` it is to be seen in the graph, which takes a table's place.
    fn select_commit_id(&mut self, id: &str, scroll: bool, cx: &mut Context<Self>) {
        if scroll {
            self.table = None;
            cx.notify();
        }
        let Some(loaded) = self.loaded.clone() else {
            return;
        };
        let Some(index) = loaded.snap.commits.iter().position(|c| c.id == id) else {
            self.rebuild_items();
            return;
        };
        match loaded.graph.row_of(index) {
            Some(row) => {
                if let Some(fold) = loaded.graph.fold_of(row) {
                    self.expanded.insert(fold.start);
                }
                self.rebuild_items();
                self.select(Sel::Commit(index as u32), scroll, cx);
            }
            None => self.rebuild_items(),
        }
    }

    fn close_panel(&mut self, cx: &mut Context<Self>) {
        if self.diff_big {
            self.set_big(false, cx);
        }
        self.panel_open = false;
        self.selected = None;
        self.selected_stash = None;
        cx.notify();
    }

    /// Selects a commit in the graph, keeping the right panel as it is.
    fn reveal_commit(&mut self, id: &str, cx: &mut Context<Self>) {
        let right = self.right;
        let open = self.panel_open;
        self.select_commit_id(id, true, cx);
        if right != Right::Detail {
            self.right = right;
            self.panel_open = open;
        }
        cx.notify();
    }

    // Actions.

    fn on_prev(&mut self, _: &SelectPrev, _: &mut Window, cx: &mut Context<Self>) {
        self.move_selection(-1, cx);
    }

    fn on_next(&mut self, _: &SelectNext, _: &mut Window, cx: &mut Context<Self>) {
        self.move_selection(1, cx);
    }

    fn move_selection(&mut self, step: isize, cx: &mut Context<Self>) {
        let len = self.items.len();
        // The keys move through the graph: not behind a table.
        if len == 0 || self.table.is_some() {
            return;
        }
        let next = match self.selected_index() {
            Some(i) => (i as isize + step).clamp(0, len as isize - 1) as usize,
            None => 0,
        };
        if let Some(sel) = self.items.get(next).and_then(|item| self.item_sel(item)) {
            self.select(sel, true, cx);
        }
    }

    fn on_open(&mut self, _: &OpenItem, _: &mut Window, cx: &mut Context<Self>) {
        match self.selected.clone() {
            Some(Sel::Fold(start)) => self.expand(start, cx),
            Some(sel) => self.select(sel, true, cx),
            None => self.move_selection(1, cx),
        }
    }

    /// Mod+Shift+M and the diff headers' button: the diff large or back.
    fn on_toggle_big(&mut self, _: &ToggleDiffSize, _: &mut Window, cx: &mut Context<Self>) {
        let big = !self.diff_big && self.panel_open;
        self.set_big(big, cx);
    }

    fn set_big(&mut self, big: bool, cx: &mut Context<Self>) {
        self.diff_big = big;
        self.detail.update(cx, |p, cx| p.set_big(big, cx));
        self.changes_panel.update(cx, |p, cx| p.set_big(big, cx));
        self.compare_panel.update(cx, |p, cx| p.set_big(big, cx));
        self.history_panel.update(cx, |p, cx| p.set_big(big, cx));
        self.pr_panel.update(cx, |p, cx| p.set_big(big, cx));
        cx.notify();
    }

    /// Mod+S: saves the file being edited in the changes panel.
    fn on_save(&mut self, _: &SaveFile, window: &mut Window, cx: &mut Context<Self>) {
        self.changes_panel.update(cx, |p, cx| p.save(window, cx));
    }

    fn on_close_panel(&mut self, _: &ClosePanel, window: &mut Window, cx: &mut Context<Self>) {
        if self.diff_big {
            self.set_big(false, cx);
            return;
        }
        // The panel first, then the table under it.
        if self.table.is_some() && !self.panel_open {
            return self.close_table(window, cx);
        }
        if !self.query.is_empty() {
            self.search.update(cx, |s, cx| s.set_value("", window, cx));
            self.query.clear();
            self.rebuild_items();
        }
        self.close_panel(cx);
        window.focus(&self.focus, cx);
    }

    fn on_search(&mut self, _: &SearchCommits, window: &mut Window, cx: &mut Context<Self>) {
        self.search.update(cx, |s, cx| s.focus(window, cx));
    }

    fn on_reload(&mut self, _: &Reload, _: &mut Window, cx: &mut Context<Self>) {
        self.reload(cx);
    }

    fn is_open(&self, section: Section, cx: &App) -> bool {
        let shared = cx.try_global::<Unfolded>().copied().unwrap_or_default();
        match section {
            Section::Stash => shared.stash,
            Section::Tags => shared.tags,
            section => self.open[section as usize],
        }
    }

    fn set_open(&mut self, section: Section, open: bool, cx: &mut App) {
        match section {
            Section::Stash => cx.default_global::<Unfolded>().stash = open,
            Section::Tags => cx.default_global::<Unfolded>().tags = open,
            section => self.open[section as usize] = open,
        }
    }

    pub fn show_section(&mut self, section: Section, window: &mut Window, cx: &mut Context<Self>) {
        if section != Section::Changes {
            self.fold_left(false, cx);
            self.scroll_to_section(section, window, cx);
        }
        self.set_open(section, true, cx);
        match section {
            Section::Changes => {
                self.open_changes(cx);
                self.changes_panel
                    .update(cx, |p, cx| p.focus_list(window, cx));
            }
            Section::Branches => self.branch_filter.update(cx, |s, cx| s.focus(window, cx)),
            Section::PullRequests => self.show_prs(cx),
            Section::Tasks => self.ensure_tasks(cx),
            Section::Actions => self.ensure_runs(cx),
            _ => {}
        }
        cx.notify();
    }

    /// Shows the uncommitted changes and the commit box, even when there
    /// are no changes (to amend the last commit's message).
    fn open_changes(&mut self, cx: &mut Context<Self>) {
        if !self.changes.is_empty() {
            self.select(Sel::Uncommitted, true, cx);
        } else {
            self.selected = None;
            self.update_changes_panel(true, cx);
            self.right = Right::Changes;
            self.panel_open = true;
            cx.notify();
        }
    }

    fn on_stage_all(&mut self, _: &StageAll, window: &mut Window, cx: &mut Context<Self>) {
        self.open_changes(cx);
        self.changes_panel
            .update(cx, |p, cx| p.stage_all(window, cx));
    }

    fn on_commit(&mut self, _: &Commit, window: &mut Window, cx: &mut Context<Self>) {
        let showing = self.panel_open && self.right == Right::Changes;
        self.open_changes(cx);
        self.changes_panel.update(cx, |p, cx| {
            if showing {
                p.commit(window, cx)
            } else {
                p.focus_summary(window, cx)
            }
        });
    }

    fn on_amend(&mut self, _: &Amend, window: &mut Window, cx: &mut Context<Self>) {
        self.open_changes(cx);
        self.changes_panel
            .update(cx, |p, cx| p.amend_shortcut(window, cx));
    }

    fn on_discard(&mut self, _: &Discard, window: &mut Window, cx: &mut Context<Self>) {
        if self.panel_open && self.right == Right::Changes {
            self.changes_panel
                .update(cx, |p, cx| p.discard_selected(window, cx));
        }
    }

    // Branches and tags.

    fn refs(&self) -> Vec<Ref> {
        self.loaded
            .as_ref()
            .map(|l| l.snap.refs.clone())
            .unwrap_or_default()
    }

    fn current_branch(&self) -> Option<String> {
        self.loaded
            .as_ref()
            .and_then(|l| l.snap.summary.current_branch.clone())
    }

    fn names_of(&self, kind: RefKind) -> Vec<String> {
        self.refs()
            .into_iter()
            .filter(|r| r.kind == kind)
            .map(|r| r.name)
            .collect()
    }

    /// Short description of a commit: `a1b2c3d Fix the login`.
    fn commit_label(&self, id: &str) -> String {
        self.loaded
            .as_ref()
            .and_then(|l| l.snap.commits.iter().find(|c| c.id == id))
            .map(|c| format!("{} {}", c.short_id(), c.subject))
            .unwrap_or_else(|| id.chars().take(7).collect())
    }

    /// Asks for a name and creates a branch at `start` (a commit id or ref
    /// name; `None` is the current commit).
    pub fn new_branch(
        &mut self,
        start: Option<(String, String)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.branch_form(start, String::new(), None, window, cx);
    }

    /// [`Self::new_branch`] with a name already written; `then` runs once
    /// the branch is made.
    fn branch_form(
        &mut self,
        start: Option<(String, String)>,
        value: String,
        then: Option<repo_ops::AfterPush>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let from = match &start {
            Some((_, label)) => label.clone(),
            None => self.current_branch().unwrap_or_else(|| t(cx, "detached")),
        };
        // The prefixes are set up with Jira: folders without it have none.
        let prefixes = match self.jira(cx) {
            Some(_) => crate::branch_prefix::list(cx),
            None => Vec::new(),
        };
        let from_card = then.is_some();
        let spec = FormSpec {
            title: t(cx, "branch-new-title"),
            ok_label: t(cx, "branch-create"),
            context: Some(ta(cx, "branch-new-from", [("from", from.into())])),
            placeholder: t(cx, "branch-name"),
            value,
            check: Some((t(cx, "branch-switch-after"), true)),
            message: None,
            existing: self.names_of(RefKind::Local),
            free_text: false,
            prefixes: prefixes.clone(),
            // A branch made from a card has its card already.
            link: match &then {
                None => self.task_link(start.as_ref().map(|(s, _)| s.clone()), cx),
                Some(_) => None,
            },
        };
        let this = cx.entity().downgrade();
        let start = start.map(|(s, _)| s);
        // The form submits once; its callback is `Fn`.
        let then = std::cell::RefCell::new(then);
        NameForm::open(spec, window, cx, move |values, window, cx| {
            let start = start.clone();
            let then = then.borrow_mut().take();
            if from_card && !prefixes.is_empty() {
                let (prefix, _) = rumbo_core::tasks::split_prefix(&values.name, &prefixes);
                crate::branch_prefix::remember(prefix, cx);
            }
            this.update(cx, |this, cx| {
                this.create_branch(values.name, start, values.checked, then, window, cx)
            })
            .ok();
        });
    }

    /// Creates a branch at `start` (`None` is the current commit), then
    /// runs `then` if it worked.
    fn create_branch(
        &mut self,
        name: String,
        start: Option<String>,
        switch: bool,
        then: Option<repo_ops::AfterPush>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (repo, new) = (self.path.clone(), name.clone());
        spawn_op(
            window,
            cx,
            move || rumbo_core::write::create_branch(&repo, &new, start.as_deref(), switch),
            move |this, result, window, cx| {
                match result {
                    Ok(()) => {
                        let id = if switch {
                            "branch-switched"
                        } else {
                            "branch-created"
                        };
                        notify_ok(window, ta(cx, id, [("name", name.into())]), cx);
                        if let Some(then) = then {
                            then(this, window, cx);
                        }
                    }
                    Err(e) => show_error(window, t(cx, "error-title-branch"), &e, cx),
                }
                this.reload(cx);
            },
        );
    }

    /// Switches to a branch (a remote one gets a local branch).
    pub fn switch_to(&mut self, name: String, window: &mut Window, cx: &mut Context<Self>) {
        self.switch_then(name, None, window, cx);
    }

    /// Switches to a branch, then runs `then` if it worked. With
    /// uncommitted changes it asks first: put them in a stash (the default)
    /// or bring them along.
    pub(crate) fn switch_then(
        &mut self,
        name: String,
        then: Option<repo_ops::AfterPush>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.current_branch().as_deref() == Some(name.as_str()) {
            if let Some(then) = then {
                then(self, window, cx);
            }
            return;
        }
        if self.changes.is_empty() {
            return self.switch_now(name, false, then, window, cx);
        }
        // The choices are `Fn`; `then` runs once, from whichever is taken.
        let then = Rc::new(std::cell::RefCell::new(then));
        let weak = cx.entity().downgrade();
        let choice = |label: String, primary: bool, stash: bool| {
            let (weak, name, then) = (weak.clone(), name.clone(), then.clone());
            Choice::new(label, primary, move |window, cx| {
                let then = then.borrow_mut().take();
                weak.update(cx, |this, cx| {
                    this.switch_now(name.clone(), stash, then, window, cx)
                })
                .ok();
            })
        };
        let choices = vec![
            choice(t(cx, "switch-carry"), false, false),
            choice(t(cx, "switch-stash"), true, true),
        ];
        choose(
            window,
            ta(cx, "switch-changes-title", [("name", name.clone().into())]),
            ta(
                cx,
                "switch-changes-body",
                [
                    ("count", self.changes.len().into()),
                    ("name", name.clone().into()),
                ],
            ),
            choices,
            cx,
        );
    }

    /// Switches, first putting the uncommitted changes in a stash when
    /// `stash` is set (they come back with "Pop"). If switching fails, the
    /// stash is applied back, so nothing is left aside by surprise.
    fn switch_now(
        &mut self,
        name: String,
        stash: bool,
        then: Option<repo_ops::AfterPush>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let repo = self.path.clone();
        let carry = !stash && !self.changes.is_empty();
        let target = name.clone();
        let from = self.current_branch().unwrap_or_else(|| t(cx, "detached"));
        let message = ta(
            cx,
            "auto-stash-message",
            [("from", from.into()), ("to", name.clone().into())],
        );
        spawn_op(
            window,
            cx,
            move || {
                let stashed = stash && rumbo_core::stash::save(&repo, Some(&message), true)?;
                let result = rumbo_core::write::switch_branch(&repo, &target);
                if result.is_err() && stashed {
                    let _ = rumbo_core::stash::apply(&repo, 0, true);
                }
                result.map(|()| stashed)
            },
            move |this, result, window, cx| {
                match result {
                    Ok(stashed) => {
                        let id = if stashed {
                            "branch-switched-stash"
                        } else if carry {
                            "branch-switched-carry"
                        } else {
                            "branch-switched"
                        };
                        notify_ok(window, ta(cx, id, [("name", name.into())]), cx);
                        this.reload(cx);
                        if let Some(then) = then {
                            then(this, window, cx);
                        }
                        return;
                    }
                    Err(e) => {
                        let title = ta(cx, "error-title-switch", [("name", name.into())]);
                        show_error(window, title, &e, cx);
                    }
                }
                this.reload(cx);
            },
        );
    }

    fn rename_branch(&mut self, old: String, window: &mut Window, cx: &mut Context<Self>) {
        let spec = FormSpec {
            title: ta(cx, "branch-rename-title", [("name", old.clone().into())]),
            ok_label: t(cx, "rename"),
            context: None,
            placeholder: t(cx, "branch-name"),
            value: old.clone(),
            check: None,
            message: None,
            existing: self
                .names_of(RefKind::Local)
                .into_iter()
                .filter(|n| *n != old)
                .collect(),
            free_text: false,
            prefixes: Vec::new(),
            link: None,
        };
        let this = cx.entity().downgrade();
        NameForm::open(spec, window, cx, move |values, window, cx| {
            let old = old.clone();
            this.update(cx, |this, cx| {
                if values.name == old {
                    return;
                }
                let repo = this.path.clone();
                let new = values.name.clone();
                spawn_op(
                    window,
                    cx,
                    move || rumbo_core::write::rename_branch(&repo, &old, &new),
                    move |this, result, window, cx| {
                        match result {
                            Ok(()) => notify_ok(
                                window,
                                ta(cx, "branch-renamed", [("name", values.name.into())]),
                                cx,
                            ),
                            Err(e) => show_error(window, t(cx, "error-title-branch"), &e, cx),
                        }
                        this.reload(cx);
                    },
                );
            })
            .ok();
        });
    }

    fn delete_branch(&mut self, name: String, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.entity().downgrade();
        let title = ta(cx, "branch-delete-title", [("name", name.clone().into())]);
        let mut body = t(cx, "branch-delete-body");
        if let Some(leaving) = self.leaving_text(&name, cx) {
            body = format!("{body} {leaving}");
        }
        // A card's branch: only the branch, or the card with it.
        if let Some(key) = self.task_of(&name, cx) {
            let choice = |with_card: bool, label: &str| {
                let (this, name, key) = (this.clone(), name.clone(), key.clone());
                Choice::new(t(cx, label), !with_card, move |window, cx| {
                    let (name, card) = (name.clone(), with_card.then(|| key.clone()));
                    this.update(cx, |this, cx| this.remove_branch(name, card, window, cx))
                        .ok();
                })
            };
            let choices = vec![
                choice(true, "branch-delete-with-task"),
                choice(false, "branch-delete-only"),
            ];
            let about = ta(cx, "branch-delete-task", [("key", key.clone().into())]);
            return choose(window, title, format!("{body} {about}"), choices, cx);
        }
        confirm(
            window,
            title,
            body,
            t(cx, "delete"),
            true,
            cx,
            move |window, cx| {
                let name = name.clone();
                this.update(cx, |this, cx| this.remove_branch(name, None, window, cx))
                    .ok();
            },
        );
    }

    /// The branch to go to before deleting `name`, when it is the current
    /// one.
    fn leave_to(&self, name: &str) -> Option<String> {
        if self.current_branch().as_deref() != Some(name) {
            return None;
        }
        self.summary()
            .and_then(|s| s.base_branch.clone())
            .filter(|b| b != name && self.names_of(RefKind::Local).contains(b))
    }

    fn leaving_text(&self, name: &str, cx: &App) -> Option<String> {
        let base = self.leave_to(name)?;
        Some(ta(cx, "branch-delete-leaving", [("base", base.into())]))
    }

    /// Whether `name` can be deleted: not the current branch, or there is
    /// a base branch to go to first.
    fn can_delete_branch(&self, name: &str) -> bool {
        self.current_branch().as_deref() != Some(name) || self.leave_to(name).is_some()
    }

    /// Deletes a branch the person agreed to delete, leaving it first when
    /// it is the current one, and then its card when `card` is its key.
    fn remove_branch(
        &mut self,
        name: String,
        card: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match self.leave_to(&name) {
            Some(base) => self.switch_then(
                base,
                Some(Box::new(move |this, window, cx| {
                    this.run_delete_branch(name, card, false, window, cx)
                })),
                window,
                cx,
            ),
            None => self.run_delete_branch(name, card, false, window, cx),
        }
    }

    fn run_delete_branch(
        &mut self,
        name: String,
        card: Option<String>,
        force: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let repo = self.path.clone();
        let target = name.clone();
        spawn_op(
            window,
            cx,
            move || rumbo_core::write::delete_branch(&repo, &target, force),
            move |this, result, window, cx| {
                match result {
                    Ok(()) => {
                        notify_ok(
                            window,
                            ta(cx, "branch-deleted", [("name", name.into())]),
                            cx,
                        );
                        // The card goes only once the branch is gone.
                        if let Some(key) = card {
                            this.run_delete_task(key, window, cx);
                        }
                    }
                    Err(e) if rumbo_core::problem::of(&e) == Problem::NotMerged && !force => {
                        // Losing commits needs a second, explicit yes.
                        let weak = cx.entity().downgrade();
                        let title = ta(
                            cx,
                            "branch-delete-unmerged-title",
                            [("name", name.clone().into())],
                        );
                        confirm(
                            window,
                            title,
                            t(cx, "branch-delete-unmerged-body"),
                            t(cx, "branch-delete-force"),
                            true,
                            cx,
                            move |window, cx| {
                                let (name, card) = (name.clone(), card.clone());
                                weak.update(cx, |this, cx| {
                                    this.run_delete_branch(name, card, true, window, cx)
                                })
                                .ok();
                            },
                        );
                    }
                    Err(e) => show_error(window, t(cx, "error-title-branch"), &e, cx),
                }
                this.reload(cx);
            },
        );
    }

    fn new_tag(&mut self, target: String, window: &mut Window, cx: &mut Context<Self>) {
        let spec = FormSpec {
            title: t(cx, "tag-new-title"),
            ok_label: t(cx, "tag-create"),
            context: Some(ta(
                cx,
                "tag-on",
                [("commit", self.commit_label(&target).into())],
            )),
            placeholder: t(cx, "tag-name"),
            value: String::new(),
            check: Some((t(cx, "tag-annotated"), false)),
            message: Some(t(cx, "tag-message")),
            existing: self.names_of(RefKind::Tag),
            free_text: false,
            prefixes: Vec::new(),
            link: None,
        };
        let this = cx.entity().downgrade();
        NameForm::open(spec, window, cx, move |values, window, cx| {
            let target = target.clone();
            this.update(cx, |this, cx| {
                let repo = this.path.clone();
                let name = values.name.clone();
                // An annotated tag needs a message; use the name if empty.
                let message = values.checked.then(|| {
                    if values.message.trim().is_empty() {
                        values.name.clone()
                    } else {
                        values.message.clone()
                    }
                });
                spawn_op(
                    window,
                    cx,
                    move || {
                        rumbo_core::write::create_tag(&repo, &name, &target, message.as_deref())
                    },
                    move |this, result, window, cx| {
                        match result {
                            Ok(()) => notify_ok(
                                window,
                                ta(cx, "tag-created", [("name", values.name.into())]),
                                cx,
                            ),
                            Err(e) => show_error(window, t(cx, "error-title-tag"), &e, cx),
                        }
                        this.reload(cx);
                    },
                );
            })
            .ok();
        });
    }

    fn delete_tag(&mut self, name: String, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.entity().downgrade();
        let title = ta(cx, "tag-delete-title", [("name", name.clone().into())]);
        confirm(
            window,
            title,
            t(cx, "tag-delete-body"),
            t(cx, "delete"),
            true,
            cx,
            move |window, cx| {
                let name = name.clone();
                this.update(cx, |this, cx| {
                    let repo = this.path.clone();
                    let target = name.clone();
                    spawn_op(
                        window,
                        cx,
                        move || rumbo_core::write::delete_tag(&repo, &target),
                        move |this, result, window, cx| {
                            match result {
                                Ok(()) => notify_ok(
                                    window,
                                    ta(cx, "tag-deleted", [("name", name.into())]),
                                    cx,
                                ),
                                Err(e) => show_error(window, t(cx, "error-title-tag"), &e, cx),
                            }
                            this.reload(cx);
                        },
                    );
                })
                .ok();
            },
        );
    }

    /// The context menu of a branch or tag in the left column.
    fn ref_menu(
        weak: WeakEntity<Self>,
        r: Ref,
        current: Option<String>,
        window: &mut Window,
        cx: &mut Context<PopupMenu>,
        menu: PopupMenu,
    ) -> PopupMenu {
        let item = |label: &str| PopupMenuItem::new(t(cx, label));
        let on = |f: fn(&mut Self, Ref, &mut Window, &mut Context<Self>)| {
            let (weak, r) = (weak.clone(), r.clone());
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                let r = r.clone();
                weak.update(cx, |this, cx| f(this, r, window, cx)).ok();
            }
        };
        let is_current = r.kind == RefKind::Local && current.as_deref() == Some(r.name.as_str());
        let can_delete = weak
            .read_with(cx, |this, _| this.can_delete_branch(&r.name))
            .unwrap_or(false);
        let from = |this: &mut Self, r: Ref, w: &mut Window, cx: &mut Context<Self>| {
            this.new_branch(Some((r.name.clone(), r.name.clone())), w, cx)
        };
        // Merge, rebase and compare with the current branch.
        let integrate = |menu: PopupMenu| -> PopupMenu {
            let Some(cur) = current.clone() else {
                return menu;
            };
            if is_current {
                return menu.separator().item(
                    item("branch-compare-other")
                        .on_click(on(|this, _, _, cx| this.compare_with(None, cx))),
                );
            }
            let args = |id: &str| ta(cx, id, [("current", cur.clone().into())]);
            menu.separator()
                .item(
                    PopupMenuItem::new(args("branch-merge-into"))
                        .on_click(on(|this, r, w, cx| this.merge_branch(r.name, w, cx))),
                )
                .item(
                    PopupMenuItem::new(args("branch-rebase-onto"))
                        .on_click(on(|this, r, w, cx| this.rebase_onto(r.name, w, cx))),
                )
                .item(
                    item("branch-compare")
                        .on_click(on(|this, r, _, cx| this.compare_with(Some(r.name), cx))),
                )
        };
        let current_name = current.clone().unwrap_or_else(|| t(cx, "detached"));
        let menu = match r.kind {
            RefKind::Local => menu
                .item(
                    item("branch-switch")
                        .disabled(is_current)
                        .on_click(on(|this, r, w, cx| this.switch_to(r.name, w, cx))),
                )
                .item(item("branch-create-from").on_click(on(from)))
                .item(
                    item("tag-create-here")
                        .on_click(on(|this, r, w, cx| this.new_tag(r.target, w, cx))),
                )
                .map(integrate)
                .separator()
                .item(
                    item("branch-rename")
                        .on_click(on(|this, r, w, cx| this.rename_branch(r.name, w, cx))),
                )
                .item(
                    item("branch-delete")
                        .disabled(!can_delete)
                        .on_click(on(|this, r, w, cx| this.delete_branch(r.name, w, cx))),
                ),
            RefKind::Remote => menu
                .item(item("branch-switch").on_click(on(|this, r, w, cx| {
                    let name = branch_name(&r).to_string();
                    this.switch_to(name, w, cx)
                })))
                .item(item("branch-create-from").on_click(on(from)))
                .map(integrate),
            RefKind::Tag => menu
                .item(item("branch-create-from").on_click(on(from)))
                .item(
                    item("tag-push")
                        .on_click(on(|this, r, w, cx| this.push_tags(Some(r.name), w, cx))),
                )
                .separator()
                .item(
                    item("tag-delete")
                        .on_click(on(|this, r, w, cx| this.delete_tag(r.name, w, cx))),
                ),
        };
        // Moving the current branch to the commit this points to.
        let target = r.target.clone();
        Self::reset_submenu(weak, target, current_name, window, cx, menu.separator())
    }

    /// "Reset <branch> to this commit": soft, mixed or hard, in a submenu.
    fn reset_submenu(
        weak: WeakEntity<Self>,
        id: String,
        branch: String,
        window: &mut Window,
        cx: &mut Context<PopupMenu>,
        menu: PopupMenu,
    ) -> PopupMenu {
        let label = ta(cx, "reset-menu", [("branch", branch.into())]);
        menu.submenu(label, window, cx, move |m, _, cx| {
            let pick = |mode: ResetMode| {
                let (weak, id) = (weak.clone(), id.clone());
                move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                    let id = id.clone();
                    weak.update(cx, |this, cx| this.reset_with(id, mode, window, cx))
                        .ok();
                }
            };
            m.item(PopupMenuItem::new(t(cx, "reset-soft-menu")).on_click(pick(ResetMode::Soft)))
                .item(
                    PopupMenuItem::new(t(cx, "reset-mixed-menu")).on_click(pick(ResetMode::Mixed)),
                )
                .item(PopupMenuItem::new(t(cx, "reset-hard-menu")).on_click(pick(ResetMode::Hard)))
        })
    }

    /// The context menu of a commit in the graph.
    fn commit_menu(
        weak: WeakEntity<Self>,
        about: CommitMenu,
        window: &mut Window,
        cx: &mut Context<PopupMenu>,
        mut menu: PopupMenu,
    ) -> PopupMenu {
        let CommitMenu {
            id,
            label,
            branches,
            current,
            marked,
        } = about;
        {
            let (weak, id, label) = (weak.clone(), id.clone(), label.clone());
            menu = menu.item(PopupMenuItem::new(t(cx, "branch-create-here")).on_click(
                move |_, window, cx| {
                    let start = Some((id.clone(), label.clone()));
                    weak.update(cx, |this, cx| this.new_branch(start, window, cx))
                        .ok();
                },
            ));
        }
        {
            let (weak, id) = (weak.clone(), id.clone());
            menu = menu.item(PopupMenuItem::new(t(cx, "tag-create-here")).on_click(
                move |_, window, cx| {
                    let id = id.clone();
                    weak.update(cx, |this, cx| this.new_tag(id, window, cx))
                        .ok();
                },
            ));
        }
        if !branches.is_empty() {
            menu = menu.separator();
            for name in branches {
                let weak = weak.clone();
                let label =
                    crate::state::ta(cx, "branch-switch-to", [("name", name.clone().into())]);
                menu = menu.item(PopupMenuItem::new(label).on_click(move |_, window, cx| {
                    let name = name.clone();
                    weak.update(cx, |this, cx| this.switch_to(name, window, cx))
                        .ok();
                }));
            }
        }
        // Rewriting the current branch: reset to here, and joining the
        // commits marked with Ctrl or Shift + click (this one among them).
        {
            let branch = current.unwrap_or_else(|| t(cx, "detached"));
            menu = Self::reset_submenu(
                weak.clone(),
                id.clone(),
                branch,
                window,
                cx,
                menu.separator(),
            );
            menu = if marked.len() >= 2 && marked.contains(&id) {
                let weak = weak.clone();
                let label = crate::state::ta(cx, "squash-marked", [("count", marked.len().into())]);
                menu.item(PopupMenuItem::new(label).on_click(move |_, window, cx| {
                    weak.update(cx, |this, cx| this.squash_marked(window, cx))
                        .ok();
                }))
            } else {
                menu.item(PopupMenuItem::new(t(cx, "squash-hint")).disabled(true))
            };
        }
        menu.separator()
            .item(
                PopupMenuItem::new(t(cx, "copy-commit-id")).on_click(move |_, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(id.clone()));
                }),
            )
    }

    // Command palette.

    fn open_palette(&mut self, mode: PaletteMode, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(palette) = &self.palette {
            palette.update(cx, |p, cx| p.set_mode(mode, window, cx));
            return;
        }
        let Some(loaded) = self.loaded.clone() else {
            return;
        };
        let commits = Arc::new(loaded.snap.commits.clone());
        let refs = loaded.snap.refs.clone();
        let current = loaded.snap.summary.current_branch.clone();
        let focus = self.focus.clone();
        let palette = cx.new(|cx| Palette::new(mode, refs, current, commits, focus, window, cx));
        let sub = cx.subscribe_in(
            &palette,
            window,
            |this, _, event: &PaletteEvent, window, cx| {
                this.close_palette(window, cx);
                match event {
                    PaletteEvent::Close => this.purpose = Purpose::Switch,
                    PaletteEvent::Action(action) => {
                        let purpose = if action.partial_eq(&SwitchBranch) {
                            Some(Purpose::Switch)
                        } else if action.partial_eq(&MergeBranch) {
                            Some(Purpose::Merge)
                        } else if action.partial_eq(&RebaseBranch) {
                            Some(Purpose::Rebase)
                        } else if action.partial_eq(&CompareBranches) {
                            Some(Purpose::Compare)
                        } else {
                            None
                        };
                        if let Some(purpose) = purpose {
                            this.pick_branch(purpose, window, cx);
                        } else {
                            window.dispatch_action(action.boxed_clone(), cx);
                        }
                    }
                    PaletteEvent::Branch(name) => {
                        let name = name.clone();
                        match std::mem::replace(&mut this.purpose, Purpose::Switch) {
                            Purpose::Switch => this.switch_to(name, window, cx),
                            Purpose::Merge => this.merge_branch(name, window, cx),
                            Purpose::Rebase => this.rebase_onto(name, window, cx),
                            Purpose::Compare => this.compare_with(Some(name), cx),
                        }
                    }
                    PaletteEvent::Commit(id) => this.select_commit_id(id, true, cx),
                }
            },
        );
        self.palette = Some(palette);
        self._palette_sub = Some(sub);
        cx.notify();
    }

    /// Opens the palette to pick a branch for `purpose`.
    fn pick_branch(&mut self, purpose: Purpose, window: &mut Window, cx: &mut Context<Self>) {
        let mode = match purpose {
            Purpose::Switch => PaletteMode::Branches,
            Purpose::Merge => PaletteMode::Merge,
            Purpose::Rebase => PaletteMode::Rebase,
            Purpose::Compare => PaletteMode::Compare,
        };
        self.open_palette(mode, window, cx);
        self.purpose = purpose;
    }

    fn close_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.palette = None;
        self._palette_sub = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// Selected commit id and its label, for "create branch" with Mod+Shift+B.
    fn selected_start(&self) -> Option<(String, String)> {
        let id = self.selected_id()?;
        let label = self.commit_label(&id);
        Some((id, label))
    }

    /// Alt+Up / Alt+Down: previous or next conflict.
    fn conflict_step(&mut self, step: isize, cx: &mut Context<Self>) {
        if !self.in_conflict() {
            return;
        }
        if !(self.panel_open && self.right == Right::Conflicts) {
            self.show_conflicts(cx);
            return;
        }
        self.conflicts_panel.update(cx, |p, cx| p.step(step, cx));
    }

    /// Alt+1 / 2 / 3: resolve the chosen conflict.
    fn conflict_pick(&mut self, pick: Pick, window: &mut Window, cx: &mut Context<Self>) {
        if self.panel_open && self.right == Right::Conflicts {
            self.conflicts_panel
                .update(cx, |p, cx| p.pick_current(pick, window, cx));
        }
    }

    // Rendering.

    fn status_lines(&self, repo: &RepoSummary, cx: &App) -> Vec<String> {
        let mut out = Vec::new();
        match &repo.base_branch {
            Some(base) if Some(base) != repo.current_branch.as_ref() => {
                let base = base.as_str();
                out.push(ta(
                    cx,
                    "status-ahead",
                    [("count", repo.ahead.into()), ("base", base.into())],
                ));
                out.push(ta(
                    cx,
                    "status-behind",
                    [("count", repo.behind.into()), ("base", base.into())],
                ));
            }
            Some(_) => out.push(t(cx, "status-on-base")),
            None => out.push(t(cx, "status-no-base")),
        }
        out.push(match (repo.unpushed, repo.unpulled) {
            (Some(up), Some(down)) => ta(
                cx,
                "status-sync",
                [("push", up.into()), ("pull", down.into())],
            ),
            _ => t(cx, "status-no-upstream"),
        });
        out.push(match self.changes.len() {
            0 => t(cx, "status-no-changes"),
            n => ta(cx, "status-changed-files", [("count", n.into())]),
        });
        out
    }

    fn section_header(
        &self,
        section: Section,
        title: String,
        count: Option<usize>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let open = self.is_open(section, cx);
        let (muted_fg, hover, muted) = (theme.muted_foreground, theme.list_hover, theme.muted);
        let anchor = self.left_anchor.as_ref().filter(|(s, _)| *s == section);
        let header = h_flex()
            .id(("section", section as usize))
            .anchor_scroll(anchor.map(|(_, a)| a.clone()));
        let header = if section == Section::PullRequests {
            self.pr_drop(header, cx)
        } else {
            header
        };
        header
            .px_3()
            .h(px(28.0))
            .gap_1()
            .rounded_md()
            .cursor_pointer()
            .hover(move |s| s.bg(hover))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.set_open(section, !open, cx);
                if section == Section::Changes {
                    this.open[0] = true;
                    this.open_changes(cx);
                }
                if section == Section::PullRequests && this.open[section as usize] {
                    this.ensure_prs(cx);
                }
                if section == Section::Actions && this.open[section as usize] {
                    this.ensure_runs(cx);
                }
                if section == Section::Tasks && this.open[section as usize] {
                    this.ensure_tasks(cx);
                }
                cx.notify();
            }))
            .child(
                Icon::new(if open {
                    IconName::ChevronDown
                } else {
                    IconName::ChevronRight
                })
                .xsmall()
                .text_color(muted_fg),
            )
            .child(
                div()
                    .flex_1()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(muted_fg)
                    .child(title.to_uppercase()),
            )
            .when_some(count.filter(|c| *c > 0), |d, c| {
                d.child(
                    div()
                        .px_1p5()
                        .rounded_full()
                        .bg(muted)
                        .text_xs()
                        .text_color(muted_fg)
                        .child(c.to_string()),
                )
            })
            // The cards have their board instead.
            .when(!matches!(section, Section::Changes | Section::Tasks), |d| {
                d.child(self.table_button(section, cx))
            })
            .children(self.section_buttons(section, cx))
    }

    /// What can be done from a section's header, besides unfolding it.
    fn section_buttons(&self, section: Section, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if self.loaded.is_none() && section != Section::Tasks {
            return Vec::new();
        }
        match section {
            Section::Stash => vec![
                Button::new("new-stash")
                    .ghost()
                    .xsmall()
                    .icon(IconName::Plus)
                    .tooltip(t(cx, "stash-save-title"))
                    .on_click(cx.listener(|this, _, window, cx| {
                        cx.stop_propagation();
                        this.save_stash(window, cx)
                    }))
                    .into_any_element(),
            ],
            Section::Branches => vec![
                Button::new("new-branch")
                    .ghost()
                    .xsmall()
                    .icon(IconName::Plus)
                    .tooltip(t(cx, "branch-new"))
                    .on_click(cx.listener(|this, _, window, cx| {
                        cx.stop_propagation();
                        this.new_branch(None, window, cx)
                    }))
                    .into_any_element(),
            ],
            Section::PullRequests => self.pr_header_buttons(cx),
            Section::Actions => vec![self.run_header_button(cx).into_any_element()],
            Section::Tasks => self.task_header_buttons(cx),
            Section::Changes | Section::Tags => Vec::new(),
        }
    }

    fn branch_row(
        &self,
        r: &Ref,
        graph: &Graph,
        current: Option<&str>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let dark = theme.is_dark();
        let (hover, muted_fg, active) =
            (theme.list_hover, theme.muted_foreground, theme.list_active);
        let name = branch_of(r);
        let is_current = r.kind == RefKind::Local && Some(r.name.as_str()) == current;
        let merged = name.is_some_and(|n| graph.merged.contains(n));
        let slot = graph.slot(name);
        let color = if slot == Slot::Unknown && r.kind == RefKind::Tag {
            muted_fg
        } else {
            slot_color(slot, dark)
        };
        let target = r.target.clone();
        let selected = match (&self.selected, &self.loaded) {
            (Some(Sel::Commit(c)), Some(l)) => l
                .snap
                .commits
                .get(*c as usize)
                .is_some_and(|c| c.id == target),
            _ => false,
        };
        let id = SharedString::from(format!("ref-{:?}-{}", r.kind, r.name));
        let weak = cx.entity().downgrade();
        let menu_ref = r.clone();
        let menu_current = current.map(str::to_string);
        let switch_name = match r.kind {
            RefKind::Tag => None,
            _ => Some(branch_name(r).to_string()),
        };
        let row = h_flex()
            .id(id)
            .pl(px(28.0))
            .pr_3()
            .h(px(26.0))
            .gap_2()
            .rounded_md()
            .text_sm()
            .cursor_pointer()
            .when(selected, |d| d.bg(active))
            .hover(move |s| s.bg(hover))
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                // Double click switches to the branch.
                if event.click_count() >= 2
                    && let Some(name) = switch_name.clone()
                {
                    this.switch_to(name, window, cx);
                } else {
                    this.select_commit_id(&target, true, cx);
                }
            }))
            .child(if r.kind == RefKind::Tag {
                div()
                    .flex_none()
                    .size(px(7.0))
                    .rounded_sm()
                    .border_1()
                    .border_color(color)
            } else if is_current {
                div()
                    .flex_none()
                    .size(px(9.0))
                    .rounded_full()
                    .border_2()
                    .border_color(color)
            } else {
                div().flex_none().size(px(7.0)).rounded_full().bg(color)
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .when(is_current, |d| d.font_weight(FontWeight::SEMIBOLD))
                    .when(merged, |d| d.text_color(muted_fg))
                    .child(r.name.clone()),
            )
            .when(merged, |d| {
                d.child(
                    div()
                        .flex_none()
                        .text_xs()
                        .text_color(muted_fg)
                        .child(t(cx, "merged")),
                )
            });
        let row = if r.kind == RefKind::Tag {
            row
        } else {
            self.branch_dnd(row, branch_col::BranchRef::of(r), color, cx)
        };
        row.context_menu(move |menu, window, cx| {
            Self::ref_menu(
                weak.clone(),
                menu_ref.clone(),
                menu_current.clone(),
                window,
                cx,
                menu,
            )
        })
    }

    fn stash_row(&self, stash: &Stash, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (hover, muted_fg, active) =
            (theme.list_hover, theme.muted_foreground, theme.list_active);
        let selected = self.selected_stash == Some(stash.index) && self.panel_open;
        let strings = i18n(cx);
        let weak = cx.entity().downgrade();
        let (show, menu_stash) = (stash.clone(), stash.clone());
        h_flex()
            .id(("stash", stash.index))
            .pl(px(28.0))
            .pr_3()
            .h(px(26.0))
            .gap_2()
            .rounded_md()
            .text_sm()
            .cursor_pointer()
            .when(selected, |d| d.bg(active))
            .hover(move |s| s.bg(hover))
            .on_click(cx.listener(move |this, _, _, cx| this.show_stash(&show, cx)))
            .child(Icon::new(IconName::Inbox).xsmall().text_color(muted_fg))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(stash.message.clone()),
            )
            .child(
                div()
                    .flex_none()
                    .text_xs()
                    .text_color(muted_fg)
                    .child(strings.ago(stash.time)),
            )
            .context_menu(move |menu, _, cx| {
                Self::stash_menu(weak.clone(), menu_stash.clone(), menu, cx)
            })
    }

    /// What can be done with a stash.
    fn stash_menu(weak: WeakEntity<Self>, stash: Stash, menu: PopupMenu, cx: &App) -> PopupMenu {
        let item = |label: &str| PopupMenuItem::new(t(cx, label));
        let on = |f: fn(&mut Self, Stash, &mut Window, &mut Context<Self>)| {
            let (weak, stash) = (weak.clone(), stash.clone());
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                let stash = stash.clone();
                weak.update(cx, |this, cx| f(this, stash, window, cx)).ok();
            }
        };
        menu.item(
            item("stash-apply").on_click(on(|this, s, w, cx| this.apply_stash(s, false, w, cx))),
        )
        .item(item("stash-pop").on_click(on(|this, s, w, cx| this.apply_stash(s, true, w, cx))))
        .item(item("stash-view").on_click(on(|this, s, _, cx| this.show_stash(&s, cx))))
        .separator()
        .item(item("stash-drop").on_click(on(|this, s, w, cx| this.drop_stash(s, w, cx))))
    }

    /// The bar over the graph while a merge or rebase waits for conflicts.
    fn render_banner(&self, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme();
        let (warning, fg, muted_fg) = (theme.warning, theme.foreground, theme.muted_foreground);
        let key = operation_key(self.op_state.as_ref());
        let files = self.conflicted.len();
        let subject = self
            .op_state
            .as_ref()
            .and_then(|s| s.subject.clone())
            .unwrap_or_default();
        let remote = self.op_state.as_ref().is_some_and(|s| s.from_remote);
        let banner = if remote {
            "banner-merge-remote".to_string()
        } else {
            format!("banner-{key}")
        };
        let mut title = ta(cx, &banner, [("name", subject.into())]);
        if let Some((step, total)) = self.op_state.as_ref().and_then(|s| s.step) {
            title.push_str(&format!(" · {step}/{total}"));
        }
        let detail = if files == 0 {
            t(cx, &format!("banner-ready-{key}"))
        } else {
            ta(cx, "banner-conflicts", [("count", files.into())])
        };
        let busy = self.is_busy();
        h_flex()
            .flex_none()
            .mx_3()
            .mt_2()
            .px_3()
            .py_2()
            .gap_3()
            .rounded_lg()
            .border_1()
            .border_color(warning.opacity(0.5))
            .bg(warning.opacity(0.10))
            .child(
                Icon::new(IconName::TriangleAlert)
                    .small()
                    .text_color(warning),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(fg)
                            .child(title),
                    )
                    .child(div().text_xs().text_color(muted_fg).child(detail)),
            )
            .when(files > 0, |d| {
                d.child(
                    Button::new("banner-resolve")
                        .small()
                        .primary()
                        .label(t(cx, "banner-resolve"))
                        .on_click(cx.listener(|this, _, _, cx| this.show_conflicts(cx))),
                )
            })
            .when(files == 0 && self.op_state.is_some(), |d| {
                d.child(
                    Button::new("banner-continue")
                        .small()
                        .primary()
                        .label(t(cx, &format!("continue-{key}")))
                        .disabled(busy)
                        .on_click(cx.listener(|this, _, w, cx| this.continue_operation(w, cx))),
                )
            })
            .child(
                Button::new("banner-abort")
                    .small()
                    .ghost()
                    .label(t(cx, &format!("abort-{key}")))
                    .disabled(busy)
                    .on_click(cx.listener(|this, _, w, cx| this.abort_operation(w, cx))),
            )
    }

    fn render_left(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (muted_fg, sidebar, border) =
            (theme.muted_foreground, theme.sidebar, theme.sidebar_border);
        let loaded = self.loaded.clone();
        let mut col = v_flex().py_2().gap_0p5();

        // Branches.
        let refs: Vec<Ref> = loaded
            .as_ref()
            .map(|l| l.snap.refs.clone())
            .unwrap_or_default();
        let filter = self.filter.clone();
        let wanted = |r: &&Ref| filter.is_empty() || r.name.to_lowercase().contains(&filter);
        let local: Vec<&Ref> = refs
            .iter()
            .filter(|r| r.kind == RefKind::Local)
            .filter(wanted)
            .collect();
        let remote: Vec<&Ref> = refs
            .iter()
            .filter(|r| r.kind == RefKind::Remote)
            .filter(wanted)
            .collect();
        let tags: Vec<&Ref> = refs
            .iter()
            .filter(|r| r.kind == RefKind::Tag)
            .filter(wanted)
            .collect();
        col = col.child(self.section_header(
            Section::Branches,
            t(cx, "section-branches"),
            Some(refs.iter().filter(|r| r.kind == RefKind::Local).count()),
            cx,
        ));
        if self.open[Section::Branches as usize] {
            col = col.child(
                v_flex().pl(px(24.0)).pr_3().py_1().gap_1p5().child(
                    Input::new(&self.branch_filter)
                        .xsmall()
                        .prefix(Icon::new(IconName::Search).xsmall().text_color(muted_fg)),
                ),
            );
            if let Some(loaded) = &loaded {
                let graph = loaded.graph.clone();
                let current = loaded.snap.summary.current_branch.clone();
                // Without a filter: the current branch and the newest
                // others, [`RECENT_BRANCHES`] in all; the rest (remote ones
                // too) behind "+N".
                let all = self.all_branches || !filter.is_empty();
                let snap_refs = &loaded.snap.refs;
                let is_current = |r: &Ref| {
                    r.kind == RefKind::Local && current.as_deref() == Some(r.name.as_str())
                };
                let mut shown: Vec<&Ref> = Vec::new();
                if all {
                    // Every local branch, newest first; remote ones below.
                    for &i in &loaded.recent {
                        let r = &snap_refs[i];
                        if r.kind == RefKind::Local && local.iter().any(|l| l.name == r.name) {
                            shown.push(r);
                        }
                    }
                } else {
                    let has_current = loaded.recent.iter().any(|&i| is_current(&snap_refs[i]));
                    let mut others = RECENT_BRANCHES - usize::from(has_current);
                    for &i in &loaded.recent {
                        let r = &snap_refs[i];
                        if is_current(r) {
                            shown.push(r);
                        } else if others > 0 {
                            others -= 1;
                            shown.push(r);
                        }
                    }
                }
                for r in &shown {
                    col = col.child(self.branch_row(r, &graph, current.as_deref(), cx));
                }
                let hidden = if all {
                    0
                } else {
                    (local.len() + remote.len()).saturating_sub(shown.len())
                };
                if filter.is_empty() && (hidden > 0 || self.all_branches) {
                    let label = if self.all_branches {
                        t(cx, "branches-show-fewer")
                    } else {
                        ta(cx, "branches-show-more", [("count", hidden.into())])
                    };
                    col = col.child(
                        div()
                            .id("branches-more")
                            .ml(px(28.0))
                            .mr_3()
                            .my_0p5()
                            .px_1p5()
                            .h(px(22.0))
                            .flex()
                            .items_center()
                            .rounded_md()
                            .text_xs()
                            .text_color(muted_fg)
                            .cursor_pointer()
                            .hover(|s| s.bg(cx.theme().list_hover))
                            .child(label)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.all_branches = !this.all_branches;
                                cx.notify();
                            })),
                    );
                }
                if all && !remote.is_empty() {
                    col = col.child(
                        div()
                            .pl(px(28.0))
                            .pt_1()
                            .text_xs()
                            .text_color(muted_fg)
                            .child(t(cx, "branches-remote")),
                    );
                    for r in remote.iter().take(300) {
                        col = col.child(self.branch_row(r, &graph, current.as_deref(), cx));
                    }
                }
            }
        }

        // Pull requests (only fetched once the section is opened).
        let pr_count = match &self.prs.status {
            pr_ops::PrStatus::Ready(list) if !self.prs.old => Some(list.len()),
            _ => None,
        };
        col = col.child(self.section_header(
            Section::PullRequests,
            t(cx, "section-prs"),
            pr_count,
            cx,
        ));
        if self.open[Section::PullRequests as usize] {
            col = col.children(self.render_prs(cx));
        }

        // Tasks (only fetched once the section is opened).
        if !settings(cx).jira_accounts.is_empty() {
            col = col.child(self.section_header(
                Section::Tasks,
                t(cx, "section-tasks"),
                self.tasks.count(),
                cx,
            ));
            if self.open[Section::Tasks as usize] {
                col = col.children(self.render_tasks(cx));
            }
        }

        // Stash.
        let stashes = self.stashes.clone();
        col = col.child(self.section_header(
            Section::Stash,
            t(cx, "section-stash"),
            Some(stashes.len()),
            cx,
        ));
        if self.is_open(Section::Stash, cx) {
            if stashes.is_empty() {
                col = col.child(
                    div()
                        .pl(px(28.0))
                        .pr_3()
                        .pb_1()
                        .text_xs()
                        .text_color(muted_fg)
                        .child(t(cx, "stash-empty")),
                );
            }
            for stash in stashes.iter().take(100) {
                col = col.child(self.stash_row(stash, cx));
            }
        }

        // Tags.
        col = col.child(self.section_header(
            Section::Tags,
            t(cx, "section-tags"),
            Some(refs.iter().filter(|r| r.kind == RefKind::Tag).count()),
            cx,
        ));
        if self.is_open(Section::Tags, cx) {
            if tags.is_empty() {
                col = col.child(
                    div()
                        .pl(px(28.0))
                        .text_xs()
                        .text_color(muted_fg)
                        .child(t(cx, "no-tags")),
                );
            } else if let Some(loaded) = &loaded {
                let graph = loaded.graph.clone();
                for r in tags.iter().rev().take(200) {
                    col = col.child(self.branch_row(r, &graph, None, cx));
                }
            }
        }

        // GitHub Actions (only asked for once the section is opened). The
        // count is of what is not over, known while it is open.
        let actions = self.open[Section::Actions as usize];
        col = col.child(self.section_header(
            Section::Actions,
            t(cx, "section-runs"),
            actions.then(|| self.runs.active()),
            cx,
        ));
        if actions {
            col = col.children(self.render_runs(cx));
        }

        v_flex()
            .relative()
            .size_full()
            .bg(crate::glass::surface(sidebar, cx))
            .border_r_1()
            .border_color(border)
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(
                        div()
                            .id("left")
                            .size_full()
                            .overflow_y_scroll()
                            .track_scroll(&self.left_scroll)
                            .px_1()
                            .child(col),
                    )
                    .smooth_scrollbar(&self.left_scroll),
            )
            .child(self.edge_arrow(cx))
    }

    fn render_rows(
        &mut self,
        range: Range<usize>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let Some(loaded) = self.loaded.clone() else {
            return Vec::new();
        };
        let items = self.items.clone();
        let theme = cx.theme();
        let dark = theme.is_dark();
        let (bg, muted_fg, hover, active, fg, border) = (
            theme.background,
            theme.muted_foreground,
            theme.list_hover,
            theme.list_active,
            theme.foreground,
            theme.border,
        );
        let mono = theme.mono_font_family.clone();
        let graph = &loaded.graph;
        let snap = &loaded.snap;
        let width = graph_width(graph.lanes_used);
        let labels = self.labels_width(cx);
        let current = snap.summary.current_branch.clone();
        let head = snap.summary.head.clone();
        let current_branch = snap.summary.current_branch.clone();
        let marked_ids = self.marked.clone();
        let strings = i18n(cx);
        let selected_index = self.selected_index();
        let base = snap.summary.base_branch.clone();
        // With uncommitted changes, a dotted line runs from their row down
        // to the current commit: its lane and the current commit's row.
        let wip_until = items
            .iter()
            .any(|i| matches!(i, ListItem::Uncommitted))
            .then(|| {
                let c = head
                    .as_deref()
                    .and_then(|h| snap.commits.iter().position(|c| c.id == h))?;
                let r = graph.row_of(c)?;
                Some((graph.rows[r].lane, r))
            })
            .flatten();
        range
            .filter_map(|i| {
                let item = items.get(i)?;
                let marked = match item {
                    ListItem::Row(r) => snap
                        .commits
                        .get(graph.commit_of[*r] as usize)
                        .is_some_and(|c| marked_ids.contains(&c.id)),
                    ListItem::Match(c) => snap
                        .commits
                        .get(*c as usize)
                        .is_some_and(|c| marked_ids.contains(&c.id)),
                    _ => false,
                };
                let selected = selected_index == Some(i) || marked;
                let row = h_flex()
                    .id(("item", i))
                    .w_full()
                    .h(px(ROW_HEIGHT))
                    .pr_3()
                    .gap_2()
                    .text_sm()
                    .cursor_pointer()
                    .when(selected, |d| d.bg(active))
                    .when(!selected, |d| d.hover(move |s| s.bg(hover)))
                    .on_click(cx.listener(move |this, e: &ClickEvent, window, cx| {
                        window.focus(&this.focus, cx);
                        // Ctrl (Cmd) or Shift + click marks commits to join.
                        let m = e.modifiers();
                        if (m.shift || m.control || m.platform) && this.mark_item(i, m.shift, cx) {
                            return;
                        }
                        if !this.marked.is_empty() {
                            this.marked.clear();
                            this.mark_anchor = None;
                        }
                        this.select_item(i, cx);
                    }));
                Some(match item {
                    ListItem::Uncommitted => {
                        let lane = head
                            .as_deref()
                            .and_then(|h| snap.commits.iter().position(|c| c.id == h))
                            .and_then(|c| graph.row_of(c))
                            .map_or(0, |r| graph.rows[r].lane);
                        let color = pending(dark);
                        let stashed = self.stashes.len();
                        row.child(graph_lead(
                            labels,
                            graph_paint::wip_cell(lane, color, width, bg),
                        ))
                        .child(
                            div()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(color)
                                .child(ta(
                                    cx,
                                    "uncommitted",
                                    [("count", self.changes.len().into())],
                                )),
                        )
                        .when(stashed > 0, |d| {
                            let tip = ta(cx, "stash-waiting", [("count", stashed.into())]);
                            d.child(
                                h_flex()
                                    .id("wip-stash")
                                    .flex_none()
                                    .gap_1()
                                    .px_1p5()
                                    .rounded_md()
                                    .border_1()
                                    .border_color(border)
                                    .text_xs()
                                    .text_color(muted_fg)
                                    .child(Icon::new(crate::icons::STASH).xsmall())
                                    .child(stashed.to_string())
                                    .tooltip(move |window, cx| {
                                        gpui_kit::component::tooltip::Tooltip::new(tip.clone())
                                            .build(window, cx)
                                    }),
                            )
                        })
                        .into_any_element()
                    }
                    ListItem::Fold(range) => {
                        let first = &graph.rows[range.start];
                        row.child(graph_lead(
                            labels,
                            graph_paint::fold_cell(first, width, dark),
                        ))
                        .child(
                            h_flex()
                                .gap_1()
                                .px_2()
                                .rounded_md()
                                .border_1()
                                .border_color(border)
                                .text_xs()
                                .text_color(muted_fg)
                                .child(Icon::new(IconName::ChevronsUpDown).xsmall())
                                .child(ta(cx, "folded-commits", [("count", range.len().into())])),
                        )
                        .into_any_element()
                    }
                    ListItem::Row(_) | ListItem::Match(_) => {
                        let (c, graph_row) = match item {
                            ListItem::Row(r) => (graph.commit_of[*r], Some(*r)),
                            ListItem::Match(c) => (*c, None),
                            _ => unreachable!(),
                        };
                        let commit = &snap.commits[c as usize];
                        let is_head = head.as_deref() == Some(commit.id.as_str());
                        let refs: Vec<&Ref> = graph
                            .refs_at
                            .get(&c)
                            .map(|v| v.iter().map(|&i| &snap.refs[i as usize]).collect())
                            .unwrap_or_default();
                        let at: &[u32] = graph.refs_at.get(&c).map_or(&[], |v| v.as_slice());
                        let remote_names: Vec<String> =
                            self.remotes.iter().map(|(n, _)| n.clone()).collect();
                        let labels = labels_at(
                            &snap.refs,
                            at,
                            current.as_deref(),
                            base.as_deref(),
                            &remote_names,
                        );
                        let (label_cell, connector) =
                            self.label_cell(i, &commit.id, labels, graph, cx);
                        let (cell, dimmed) = match graph_row {
                            Some(r) => {
                                let paint = CommitPaint {
                                    row: graph.rows[r].clone(),
                                    head: is_head,
                                    merge: commit.parents.len() > 1,
                                    connector,
                                    wip: wip_until.filter(|&(_, end)| r <= end).map(
                                        |(lane, end)| graph_paint::Wip {
                                            lane,
                                            color: pending(dark),
                                            ends_here: r == end,
                                        },
                                    ),
                                    author: Some(graph_paint::Author {
                                        picture: self
                                            .avatars
                                            .get(&commit.email.trim().to_lowercase())
                                            .cloned(),
                                        name: commit.author.clone().into(),
                                        initials: initials(&commit.author).into(),
                                        color: author_color(&commit.author, dark),
                                    }),
                                };
                                (
                                    graph_paint::commit_cell(i, paint, width, dark, bg)
                                        .into_any_element(),
                                    graph.rows[r].dimmed,
                                )
                            }
                            None => {
                                let (lane, slot, dimmed) = graph
                                    .row_of(c as usize)
                                    .map(|r| {
                                        (
                                            graph.rows[r].lane,
                                            graph.rows[r].slot,
                                            graph.rows[r].dimmed,
                                        )
                                    })
                                    .unwrap_or((0, Slot::Unknown, false));
                                (
                                    graph_paint::node_cell(
                                        lane,
                                        slot_color(slot, dark),
                                        false,
                                        width,
                                        bg,
                                    )
                                    .into_any_element(),
                                    dimmed,
                                )
                            }
                        };
                        let branches_here: Vec<String> = refs
                            .iter()
                            .filter(|r| {
                                r.kind == RefKind::Local
                                    && current.as_deref() != Some(r.name.as_str())
                            })
                            .map(|r| r.name.clone())
                            .collect();
                        let menu_current = current_branch.clone();
                        let menu_marked = marked_ids.clone();
                        let (menu_id, menu_label) = (
                            commit.id.clone(),
                            format!("{} {}", commit.short_id(), commit.subject),
                        );
                        let weak = cx.entity().downgrade();
                        row.child(h_flex().flex_none().h_full().child(label_cell).child(cell))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_color(if dimmed { muted_fg } else { fg })
                                    .when(is_head, |d| d.font_weight(FontWeight::MEDIUM))
                                    .child(commit.subject.clone()),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .w(px(56.0))
                                    .text_xs()
                                    .font_family(mono.clone())
                                    .text_color(muted_fg)
                                    .child(commit.short_id().to_string()),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .w(px(84.0))
                                    .text_right()
                                    .text_xs()
                                    .text_color(muted_fg)
                                    .child(strings.ago(commit.time)),
                            )
                            .context_menu(move |menu, window, cx| {
                                Self::commit_menu(
                                    weak.clone(),
                                    CommitMenu {
                                        id: menu_id.clone(),
                                        label: menu_label.clone(),
                                        branches: branches_here.clone(),
                                        current: menu_current.clone(),
                                        marked: menu_marked.clone(),
                                    },
                                    window,
                                    cx,
                                    menu,
                                )
                            })
                            .into_any_element()
                    }
                })
            })
            .collect()
    }

    fn render_center(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        self.keep_labels_width(cx);
        let theme = cx.theme();
        let dark = theme.is_dark();
        let (bg, muted_fg, muted, border, danger) = (
            theme.background,
            theme.muted_foreground,
            theme.muted,
            theme.border,
            theme.danger,
        );
        let mut center = v_flex().size_full().bg(crate::glass::surface(bg, cx));
        let loaded = self.loaded.clone();
        if let Some(preview) = self.render_preview(cx) {
            return center.child(preview);
        }
        if let Some(section) = self.table {
            if self.in_conflict() && loaded.is_some() {
                center = center.child(self.render_banner(cx).mb_2());
            }
            let table = self.render_table(section, cx);
            return center.child(div().flex_1().min_h_0().child(table));
        }
        let strip = h_flex()
            .flex_none()
            .px_4()
            .py_2()
            .gap_2()
            .border_b_1()
            .border_color(border)
            .when_some(loaded.as_ref(), |d, loaded| {
                let summary = &loaded.snap.summary;
                let color = slot_color(loaded.graph.slot(summary.current_branch.as_deref()), dark);
                let chips = self.status_lines(summary, cx).into_iter().map(|s| {
                    div()
                        .flex_none()
                        .px_2()
                        .py_0p5()
                        .rounded_full()
                        .bg(muted)
                        .text_xs()
                        .text_color(muted_fg)
                        .child(s)
                });
                d.child(div().flex_none().size_2().rounded_full().bg(color))
                    .child(
                        div()
                            .flex_none()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .mr_1()
                            .child(match &summary.current_branch {
                                Some(b) => b.clone(),
                                None => t(cx, "detached"),
                            }),
                    )
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_1p5()
                            .overflow_hidden()
                            .children(chips),
                    )
            })
            .when(loaded.is_none(), |d| d.child(div().flex_1()));
        center = center.child(strip);
        if self.in_conflict() && loaded.is_some() {
            center = center.child(self.render_banner(cx));
        }

        match &self.status {
            Status::Failed(e) => {
                return center.child(div().p_4().text_sm().text_color(danger).child(e.clone()));
            }
            Status::Loading | Status::Idle if loaded.is_none() => {
                return center.child(crate::skeletons::graph(14));
            }
            _ => {}
        }
        let count = self.items.len();
        if !self.query.is_empty() {
            center = center.child(
                div()
                    .flex_none()
                    .px_4()
                    .py_1()
                    .text_xs()
                    .text_color(muted_fg)
                    .child(if count == 0 {
                        t(cx, "search-none")
                    } else {
                        ta(cx, "search-results", [("count", count.into())])
                    }),
            );
        } else if count == 0 {
            center = center.child(
                div()
                    .p_4()
                    .text_sm()
                    .text_color(muted_fg)
                    .child(t(cx, "no-commits")),
            );
        }
        let list = uniform_list("graph", count, cx.processor(Self::render_rows))
            .track_scroll(&self.scroll)
            .size_full()
            .pb_2();
        center.child(
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .child(list)
                .when(count > 0, |d| d.child(self.labels_edge(cx)))
                .smooth_scrollbar(&self.scroll)
                .on_drag_move(cx.listener(Self::drag_labels_edge)),
        )
    }
}

/// The branch column of a row without labels.
/// What a commit's context menu needs to know.
struct CommitMenu {
    id: String,
    /// How the commit is named in messages.
    label: String,
    /// Local branches on it, to switch to.
    branches: Vec<String>,
    current: Option<String>,
    /// Commits marked with Ctrl or Shift + click.
    marked: Vec<String>,
}

fn empty_labels(width: f32) -> Div {
    div().flex_none().w(px(width))
}

/// An empty branch column and `cell` right after it, with no gap, so the
/// cell's lanes line up with the commit rows' lanes.
fn graph_lead(labels: f32, cell: impl IntoElement) -> Div {
    h_flex()
        .flex_none()
        .h_full()
        .child(empty_labels(labels))
        .child(cell)
}

impl RepoView {
    fn right_panel(&self) -> AnyElement {
        match self.right {
            Right::Detail => self.detail.clone().into_any_element(),
            Right::Changes => self.changes_panel.clone().into_any_element(),
            Right::Conflicts => self.conflicts_panel.clone().into_any_element(),
            Right::Compare => self.compare_panel.clone().into_any_element(),
            Right::History => self.history_panel.clone().into_any_element(),
            Right::PullRequest => self.pr_panel.clone().into_any_element(),
            Right::Run => self.run_panel.clone().into_any_element(),
            Right::Split => self.split_panel.clone().into_any_element(),
        }
    }
}

impl Render for RepoView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.loaded.is_some()
            && let Some(started) = self.timing.take()
        {
            let elapsed = started.elapsed();
            window.on_next_frame(move |_, _| {
                log_timing(&format!(
                    "graph on screen {:.0} ms after the read started",
                    elapsed.as_secs_f64() * 1000.0
                ));
            });
        }
        let lang = i18n(cx).lang();
        if self.placeholder_lang != Some(lang) {
            self.placeholder_lang = Some(lang);
            let (a, b) = (t(cx, "filter-branches"), t(cx, "search-commits"));
            self.branch_filter
                .update(cx, |s, cx| s.set_placeholder(a, window, cx));
            self.search
                .update(cx, |s, cx| s.set_placeholder(b, window, cx));
            let c = t(cx, "table-filter");
            self.table_filter
                .update(cx, |s, cx| s.set_placeholder(c, window, cx));
        }
        let toolbar = self.render_toolbar(window, cx);
        let folded = self.left_folded(cx);
        let rail = folded.then(|| self.render_rail(cx));
        let left = (!folded).then(|| self.render_left(cx));
        let center = self.render_center(cx);
        let border = cx.theme().border;
        div()
            .key_context("RepoView")
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::on_prev))
            .on_action(cx.listener(Self::on_next))
            .on_action(cx.listener(Self::on_open))
            .on_action(cx.listener(Self::on_close_panel))
            .on_action(cx.listener(Self::on_search))
            .on_action(cx.listener(Self::on_reload))
            .on_action(cx.listener(Self::on_toggle_big))
            .on_action(cx.listener(Self::on_save))
            .on_action(cx.listener(|this, _: &ShowChanges, w, cx| {
                this.show_section(Section::Changes, w, cx)
            }))
            .on_action(cx.listener(|this, _: &ShowBranches, w, cx| {
                this.show_section(Section::Branches, w, cx)
            }))
            .on_action(cx.listener(|this, _: &ShowPullRequests, w, cx| {
                this.show_section(Section::PullRequests, w, cx)
            }))
            .on_action(cx.listener(|this, _: &CreatePullRequest, w, cx| this.create_pr(w, cx)))
            .on_action(
                cx.listener(|this, _: &ShowStash, w, cx| this.show_section(Section::Stash, w, cx)),
            )
            .on_action(
                cx.listener(|this, _: &ShowTasks, w, cx| this.show_section(Section::Tasks, w, cx)),
            )
            .on_action(
                cx.listener(|this, _: &ShowRuns, w, cx| this.show_section(Section::Actions, w, cx)),
            )
            .on_action(cx.listener(Self::on_stage_all))
            .on_action(cx.listener(Self::on_commit))
            .on_action(cx.listener(Self::on_amend))
            .on_action(cx.listener(Self::on_discard))
            .on_action(cx.listener(|this, _: &CommandPalette, w, cx| {
                this.open_palette(PaletteMode::All, w, cx)
            }))
            .on_action(
                cx.listener(|this, _: &SwitchBranch, w, cx| {
                    this.pick_branch(Purpose::Switch, w, cx)
                }),
            )
            .on_action(
                cx.listener(|this, _: &MergeBranch, w, cx| this.pick_branch(Purpose::Merge, w, cx)),
            )
            .on_action(
                cx.listener(|this, _: &RebaseBranch, w, cx| {
                    this.pick_branch(Purpose::Rebase, w, cx)
                }),
            )
            .on_action(cx.listener(|this, _: &CompareBranches, w, cx| {
                this.pick_branch(Purpose::Compare, w, cx)
            }))
            .on_action(cx.listener(|this, _: &Fetch, w, cx| this.fetch(w, cx)))
            .on_action(cx.listener(|this, _: &Pull, w, cx| this.pull(PullMode::Default, w, cx)))
            .on_action(cx.listener(|this, _: &Push, w, cx| this.push(w, cx)))
            .on_action(cx.listener(|this, _: &PushTags, w, cx| this.push_tags(None, w, cx)))
            .on_action(cx.listener(|this, _: &SaveStash, w, cx| this.save_stash(w, cx)))
            .on_action(cx.listener(|this, _: &PopStash, w, cx| this.pop_latest_stash(w, cx)))
            .on_action(cx.listener(|this, _: &ShowConflicts, _, cx| this.show_conflicts(cx)))
            .on_action(cx.listener(|this, _: &PrevConflict, _, cx| this.conflict_step(-1, cx)))
            .on_action(cx.listener(|this, _: &NextConflict, _, cx| this.conflict_step(1, cx)))
            .on_action(
                cx.listener(|this, _: &UseMine, w, cx| this.conflict_pick(Pick::Mine, w, cx)),
            )
            .on_action(
                cx.listener(|this, _: &UseTheirs, w, cx| this.conflict_pick(Pick::Theirs, w, cx)),
            )
            .on_action(
                cx.listener(|this, _: &UseBoth, w, cx| this.conflict_pick(Pick::Both, w, cx)),
            )
            .on_action(cx.listener(|this, _: &NewBranch, w, cx| {
                let start = this.selected_start();
                this.new_branch(start, w, cx)
            }))
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .child(toolbar)
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .items_stretch()
                    .children(rail)
                    .child(
                        div().flex_1().min_w_0().h_full().child(
                            h_resizable("repo")
                                .with_state(&self.resizable)
                                .child(
                                    resizable_panel()
                                        .size(px(250.0))
                                        .size_range(px(180.0)..px(480.0))
                                        .fixed()
                                        .visible(!folded)
                                        .children(left),
                                )
                                .child(resizable_panel().child(center))
                                .child(
                                    resizable_panel()
                                        .size(px(460.0))
                                        // The commit box needs room: a narrower panel
                                        // would cut its button.
                                        .size_range(px(420.0)..px(2400.0))
                                        .fixed()
                                        .visible(self.panel_open && !self.diff_big)
                                        .when(!self.diff_big, |d| {
                                            d.child(
                                                div()
                                                    .size_full()
                                                    .border_l_1()
                                                    .border_color(border)
                                                    .child(self.right_panel()),
                                            )
                                        }),
                                ),
                        ),
                    ),
            )
            .when(self.diff_big && self.panel_open, |d| {
                d.child(
                    div()
                        .id("big-diff")
                        .absolute()
                        .inset_0()
                        .occlude()
                        .bg(cx.theme().background)
                        .child(self.right_panel()),
                )
            })
            .children(self.render_popup(cx))
            .when_some(self.palette.clone(), |d, palette| {
                let theme = cx.theme();
                let (popover, border, overlay) = (theme.popover, theme.border, theme.overlay);
                d.child(
                    deferred(
                        div()
                            .id("palette-backdrop")
                            .absolute()
                            .inset_0()
                            .occlude()
                            .bg(overlay)
                            .flex()
                            .justify_center()
                            .pt(px(72.0))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, window, cx| this.close_palette(window, cx)),
                            )
                            .child(
                                div()
                                    .id("palette")
                                    .w(px(600.0))
                                    .max_h(px(500.0))
                                    .h_auto()
                                    .rounded_lg()
                                    .border_1()
                                    .border_color(border)
                                    .bg(popover)
                                    .shadow_lg()
                                    .overflow_hidden()
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation()
                                    })
                                    // Escape closes the palette only, not the
                                    // panel behind it.
                                    .on_action(|_: &gpui_kit::component::dialog::Cancel, _, _| {})
                                    .child(palette),
                            ),
                    )
                    .with_priority(1),
                )
            })
    }
}
