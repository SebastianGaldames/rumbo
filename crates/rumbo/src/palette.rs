//! Command palette (`Mod+K`): search actions, branches (to switch) and
//! commits (to jump to). `Mod+B` opens it showing only branches.

use std::sync::Arc;

use gpui_kit::component::command::{Command, CommandGroup, CommandItem, CommandState};
use gpui_kit::component::kbd::Kbd;
use gpui_kit::component::{ActiveTheme as _, Icon, IconName, IndexPath, Sizable as _, h_flex};
use gpui_kit::*;

use rumbo_core::{Commit, Ref, RefKind, branch_name};

use crate::actions::*;
use crate::state::t;

/// Commits shown at most.
const MAX_COMMITS: usize = 30;
/// Branches shown at most.
const MAX_BRANCHES: usize = 80;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    All,
    /// Pick a branch to switch to.
    Branches,
    /// Pick a branch to merge into the current one.
    Merge,
    /// Pick a branch to rebase the current one onto.
    Rebase,
    /// Pick a branch to compare with the current one.
    Compare,
}

impl Mode {
    /// Whether the palette only lists branches.
    fn branches_only(self) -> bool {
        self != Mode::All
    }
}

/// What was chosen.
pub enum PaletteEvent {
    Close,
    Action(Box<dyn Action>),
    /// Switch to this branch (a remote one by its branch name).
    Branch(String),
    Commit(String),
}

enum Choice {
    Action(usize),
    Branch(String),
    Commit(String),
}

struct ActionEntry {
    label: &'static str,
    icon: IconName,
    action: Box<dyn Action>,
}

pub struct Palette {
    mode: Mode,
    state: Entity<CommandState>,
    query: String,
    actions: Vec<ActionEntry>,
    refs: Vec<Ref>,
    current: Option<String>,
    commits: Arc<Vec<Commit>>,
    /// What each row of the last render stands for, by group.
    shown: Vec<Vec<Choice>>,
    /// The repository view, to find the keys of each action.
    repo_focus: FocusHandle,
}

impl EventEmitter<PaletteEvent> for Palette {}

impl Palette {
    pub fn new(
        mode: Mode,
        refs: Vec<Ref>,
        current: Option<String>,
        commits: Arc<Vec<Commit>>,
        repo_focus: FocusHandle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let state = cx.new(|cx| CommandState::new(window, cx));
        state.update(cx, |s, cx| s.focus(window, cx));
        let entry = |label, icon, action: Box<dyn Action>| ActionEntry {
            label,
            icon,
            action,
        };
        let actions = vec![
            entry("action-about", IconName::Info, Box::new(ShowAbout)),
            entry("action-clone", IconName::ArrowDown, Box::new(CloneRepo)),
            entry("action-create-repo", IconName::Plus, Box::new(CreateRepo)),
            entry(
                "action-github-add",
                IconName::CircleUser,
                Box::new(AddGithubAccount),
            ),
            entry(
                "action-github-accounts",
                IconName::CircleUser,
                Box::new(ManageGithubAccounts),
            ),
            entry("action-fetch", IconName::RefreshCw, Box::new(Fetch)),
            entry("action-pull", IconName::ArrowDown, Box::new(Pull)),
            entry("action-push", IconName::ArrowUp, Box::new(Push)),
            entry("action-push-tags", IconName::ArrowUp, Box::new(PushTags)),
            entry("action-merge", IconName::Network, Box::new(MergeBranch)),
            entry("action-rebase", IconName::Redo2, Box::new(RebaseBranch)),
            entry(
                "action-compare",
                IconName::Replace,
                Box::new(CompareBranches),
            ),
            entry("action-stash", IconName::Inbox, Box::new(SaveStash)),
            entry("action-pop-stash", IconName::Inbox, Box::new(PopStash)),
            entry("action-show-prs", IconName::Eye, Box::new(ShowPullRequests)),
            entry("action-show-tasks", IconName::Eye, Box::new(ShowTasks)),
            entry("action-show-runs", IconName::Eye, Box::new(ShowRuns)),
            entry(
                "action-board",
                IconName::LayoutDashboard,
                Box::new(ShowBoard),
            ),
            entry(
                "action-create-pr",
                IconName::Plus,
                Box::new(CreatePullRequest),
            ),
            entry(
                "action-conflicts",
                IconName::TriangleAlert,
                Box::new(ShowConflicts),
            ),
            entry("action-stage-all", IconName::Plus, Box::new(StageAll)),
            entry("action-commit", IconName::Check, Box::new(Commit)),
            entry("action-amend", IconName::Redo2, Box::new(Amend)),
            entry("action-discard", IconName::Undo2, Box::new(Discard)),
            entry("action-new-branch", IconName::Plus, Box::new(NewBranch)),
            entry(
                "action-switch-branch",
                IconName::Network,
                Box::new(SwitchBranch),
            ),
            entry(
                "action-show-changes",
                IconName::FileText,
                Box::new(ShowChanges),
            ),
            entry("action-search", IconName::Search, Box::new(SearchCommits)),
            entry(
                "action-expand-diff",
                IconName::Maximize,
                Box::new(ToggleDiffSize),
            ),
            entry("action-save", IconName::Check, Box::new(SaveFile)),
            entry("action-reload", IconName::RefreshCw, Box::new(Reload)),
            entry(
                "action-shortcuts",
                IconName::SquareTerminal,
                Box::new(ShowShortcuts),
            ),
        ];
        Self {
            mode,
            state,
            query: String::new(),
            actions,
            refs,
            current,
            commits,
            shown: Vec::new(),
            repo_focus,
        }
    }

    pub fn set_mode(&mut self, mode: Mode, window: &mut Window, cx: &mut Context<Self>) {
        self.mode = mode;
        self.state.update(cx, |s, cx| {
            s.set_query("", window, cx);
            s.focus(window, cx);
        });
        self.query.clear();
        cx.notify();
    }

    fn confirm(&mut self, index: IndexPath, cx: &mut Context<Self>) {
        let Some(choice) = self.shown.get(index.section).and_then(|g| g.get(index.row)) else {
            return;
        };
        let event = match choice {
            Choice::Action(i) => PaletteEvent::Action(self.actions[*i].action.boxed_clone()),
            Choice::Branch(name) => PaletteEvent::Branch(name.clone()),
            Choice::Commit(id) => PaletteEvent::Commit(id.clone()),
        };
        cx.emit(event);
    }

    fn keys_for(&self, action: &dyn Action, window: &Window) -> Option<String> {
        let binding = window.highest_precedence_binding_for_action_in(action, &self.repo_focus)?;
        let key = binding.keystrokes().first()?;
        Some(Kbd::format(&Keystroke {
            modifiers: *key.modifiers(),
            key: key.key().into(),
            key_char: None,
        }))
    }
}

fn row(icon: IconName, label: String, detail: Option<String>, keys: Option<String>) -> CommandItem {
    let search = label.clone();
    CommandItem::new().label(search).child(move |_, cx| {
        let muted_fg = cx.theme().muted_foreground;
        h_flex()
            .w_full()
            .gap_2()
            .child(Icon::new(icon.clone()).small().text_color(muted_fg))
            .child(div().flex_1().min_w_0().truncate().child(label.clone()))
            .children(
                detail
                    .clone()
                    .map(|d| div().flex_none().text_xs().text_color(muted_fg).child(d)),
            )
            .children(keys.clone().map(Kbd::label))
    })
}

impl Render for Palette {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let query = self.query.to_lowercase();
        let matches = |text: &str| query.is_empty() || text.to_lowercase().contains(&query);
        let mut groups: Vec<CommandGroup> = Vec::new();
        let mut shown: Vec<Vec<Choice>> = Vec::new();

        if self.mode == Mode::All {
            let mut group = CommandGroup::new().label(t(cx, "palette-actions"));
            let mut choices = Vec::new();
            for (i, a) in self.actions.iter().enumerate() {
                let label = t(cx, a.label);
                if !matches(&label) {
                    continue;
                }
                let keys = self.keys_for(&*a.action, window);
                group = group.item(row(a.icon.clone(), label, None, keys));
                choices.push(Choice::Action(i));
            }
            if !choices.is_empty() {
                groups.push(group);
                shown.push(choices);
            }
        }

        if self.mode.branches_only() || !query.is_empty() {
            let mut group = CommandGroup::new().label(t(cx, "palette-branches"));
            let mut choices = Vec::new();
            let locals: Vec<&str> = self
                .refs
                .iter()
                .filter(|r| r.kind == RefKind::Local)
                .map(|r| r.name.as_str())
                .collect();
            let mut refs: Vec<&Ref> = self
                .refs
                .iter()
                .filter(|r| r.kind != RefKind::Tag)
                .filter(|r| {
                    // To switch, a remote branch that has a local one shows
                    // once; to merge or compare, both are different.
                    r.kind == RefKind::Local
                        || !matches!(self.mode, Mode::All | Mode::Branches)
                        || !locals.contains(&branch_name(r))
                })
                .filter(|r| {
                    // Nothing to merge, rebase or compare with itself.
                    matches!(self.mode, Mode::All | Mode::Branches)
                        || r.kind != RefKind::Local
                        || Some(&r.name) != self.current.as_ref()
                })
                .filter(|r| !r.name.ends_with("/HEAD"))
                .filter(|r| matches(&r.name))
                .collect();
            refs.sort_by_key(|r| (r.kind != RefKind::Local, r.name.to_lowercase()));
            for r in refs.into_iter().take(MAX_BRANCHES) {
                let current = r.kind == RefKind::Local && Some(&r.name) == self.current.as_ref();
                let detail = if current {
                    Some(t(cx, "current"))
                } else if r.kind == RefKind::Remote {
                    Some(t(cx, "branch-remote-label"))
                } else {
                    None
                };
                group = group.item(row(IconName::Network, r.name.clone(), detail, None));
                choices.push(Choice::Branch(match self.mode {
                    Mode::All | Mode::Branches => branch_name(r).to_string(),
                    _ => r.name.clone(),
                }));
            }
            if !choices.is_empty() {
                groups.push(group);
                shown.push(choices);
            }
        }

        if self.mode == Mode::All && !query.is_empty() {
            let mut group = CommandGroup::new().label(t(cx, "palette-commits"));
            let mut choices = Vec::new();
            for c in self
                .commits
                .iter()
                .filter(|c| {
                    c.id.starts_with(&query)
                        || c.subject.to_lowercase().contains(&query)
                        || c.author.to_lowercase().contains(&query)
                })
                .take(MAX_COMMITS)
            {
                group = group.item(row(
                    IconName::CircleCheck,
                    c.subject.clone(),
                    Some(format!("{} · {}", c.short_id(), c.author)),
                    None,
                ));
                choices.push(Choice::Commit(c.id.clone()));
            }
            if !choices.is_empty() {
                groups.push(group);
                shown.push(choices);
            }
        }
        self.shown = shown;

        let placeholder = t(
            cx,
            match self.mode {
                Mode::All => "palette-placeholder",
                Mode::Branches => "palette-branches-placeholder",
                Mode::Merge => "palette-merge-placeholder",
                Mode::Rebase => "palette-rebase-placeholder",
                Mode::Compare => "palette-compare-placeholder",
            },
        );
        let empty = t(cx, "palette-empty");
        let (on_query, on_confirm, on_cancel) = (
            cx.entity().downgrade(),
            cx.entity().downgrade(),
            cx.entity().downgrade(),
        );
        groups
            .into_iter()
            .fold(Command::new(&self.state), |c, g| c.group(g))
            .large()
            .bordered(false)
            .filterable(false)
            .max_h(px(420.0))
            .placeholder(placeholder)
            .empty(move |_, _, cx| {
                div()
                    .p_4()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child(empty.clone())
            })
            .on_query(move |q, _, cx| {
                on_query
                    .update(cx, |this, cx| {
                        this.query = q.trim().to_string();
                        cx.notify();
                    })
                    .ok();
            })
            .on_confirm(move |index, _, cx| {
                on_confirm
                    .update(cx, |this, cx| this.confirm(index, cx))
                    .ok();
            })
            .on_cancel(move |_, cx| {
                on_cancel
                    .update(cx, |_, cx| cx.emit(PaletteEvent::Close))
                    .ok();
            })
    }
}
