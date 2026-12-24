//! Right panel for the uncommitted changes: staged and not staged files with
//! checkboxes, the diff of the chosen file split into blocks (each with its
//! own checkbox), and the commit box.

use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::component::button::{Button, ButtonCustomVariant, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::component::menu::{ContextMenuExt as _, PopupMenuItem};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, IconName, Sizable as _, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use rumbo_core::patch::{Area, FilePatch, PatchBody};
use rumbo_core::write::{self, HunkAction};
use rumbo_core::{ChangeKind, FileChange, WorkingChanges};
use rumbo_diff::RichLine;

use crate::actions::*;
use crate::diff_tools::{expand_button, file_button, mode_toggle, open_large, panel_tools};
use crate::smooth::SmoothScroll as _;

#[path = "changes_edit.rs"]
mod changes_edit;
#[path = "changes_split.rs"]
mod changes_split;
use crate::detail::{DIFF_ROW, diff_line};
use crate::ops::{confirm, notify_info, notify_ok, show_error, spawn_op};
use crate::organize::Plan;
use crate::state::{t, ta};
use crate::suggest::{self, Failed, Helper, State};
use crate::theme::{change_color, change_label, change_letter};
use changes_edit::{BlockEdit, FileView};

/// Emitted for the repository view.
pub enum ChangesEvent {
    /// Something was written: read the repository again (`full` after a
    /// commit, when the history changed too).
    Changed {
        full: bool,
    },
    Close,
    /// Show the history of this file.
    History(String),
    /// The branches and commits the AI proposes.
    Plan(Box<Plan>),
    /// Show the proposal that waits.
    ShowPlan,
}

/// What the AI was asked for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Ask {
    Message,
    Plan,
}

enum Answer {
    Message(String),
    Plan(Box<Plan>),
}

enum Row {
    Hunk(usize),
    Line(RichLine),
}

/// When a file was written and its size.
type Written = (std::time::SystemTime, u64);
/// The index and the chosen file (`None`: deleted).
type Stamp = (Written, Option<Written>);

enum PatchState {
    None,
    Loading,
    Ready {
        patch: Rc<FilePatch>,
        rows: Rc<Vec<Row>>,
    },
    Failed(String),
}

#[derive(Clone, PartialEq, Eq)]
struct Selected {
    area: Area,
    path: String,
}

/// Height of a row in the list of files.
const FILE_ROW: f32 = 26.0;
/// Each list keeps room for its title and one file.
const PANE_MIN: f32 = 60.0;
/// How long a file takes to slide into its new list, or out of the old one.
const MOVE_TIME: Duration = Duration::from_millis(200);

/// A file just checked or unchecked: it shows in its new list right away
/// (before git is done) and grows in there, while a fading copy shrinks
/// where it was, so the rows below glide instead of jumping.
struct Moving {
    path: String,
    from: Area,
    /// Where it was in the old list.
    from_index: usize,
    file: FileChange,
    /// Restarts the animations on every move.
    generation: u64,
}

pub struct ChangesPanel {
    repo: PathBuf,
    work: Rc<WorkingChanges>,
    has_head: bool,
    selected: Option<Selected>,
    /// The chosen block of the diff, for the keyboard.
    hunk: Option<usize>,
    patch: PatchState,
    generation: u64,
    busy: bool,
    list_focus: FocusHandle,
    diff_scroll: UniformListScrollHandle,
    files_scroll: ScrollHandle,
    staged_scroll: ScrollHandle,
    /// Where the line between the two lists is while it is dragged.
    split_drag: Option<f32>,
    summary: Entity<InputState>,
    body: Entity<TextareaState>,
    summary_empty: bool,
    amend: bool,
    /// The message being written before "amend" replaced it.
    draft: Option<(String, String)>,
    /// A message or a plan is on its way; the number tells it from one no
    /// longer wanted.
    asking: Option<(u64, Ask)>,
    asked: u64,
    /// The message a suggestion took the place of.
    before: Option<(String, String)>,
    /// A plan waits to be looked at.
    planned: bool,
    placeholder_lang: Option<rumbo_i18n::Lang>,
    /// Show the whole file (an editor for working files).
    whole: bool,
    /// The panel covers the whole repository view.
    big: bool,
    file_view: FileView,
    /// The files the diff was read from, as they were just before.
    stamp: Option<Stamp>,
    whole_generation: u64,
    whole_scroll: UniformListScrollHandle,
    whole_sub: Option<Subscription>,
    /// A block being edited in "changes only".
    block_edit: Option<BlockEdit>,
    block_sub: Option<Subscription>,
    /// The file last checked or unchecked, for the animation.
    moving: Option<Moving>,
    move_generation: u64,
    /// The panel's own focus, for the enlarge button.
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<ChangesEvent> for ChangesPanel {}

fn split_message(message: &str) -> (String, String) {
    let mut lines = message.lines();
    let summary = lines.next().unwrap_or_default().trim().to_string();
    let body = lines.collect::<Vec<_>>().join("\n").trim().to_string();
    (summary, body)
}

impl ChangesPanel {
    pub fn new(repo: PathBuf, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let summary = cx.new(|cx| InputState::new(window, cx));
        let body = cx.new(|cx| TextareaState::new(window, cx).auto_grow(2, 6));
        let subscriptions = vec![
            cx.subscribe_in(
                &summary,
                window,
                |this, input, event: &InputEvent, w, cx| match event {
                    InputEvent::Change => {
                        this.summary_empty = input.read(cx).value().trim().is_empty();
                        cx.notify();
                    }
                    InputEvent::PressEnter {
                        secondary: true, ..
                    } => this.commit(w, cx),
                    InputEvent::PressEnter { .. } => {
                        this.body.update(cx, |b, cx| b.focus(w, cx));
                    }
                    _ => {}
                },
            ),
            cx.subscribe_in(&body, window, |this, _, event: &InputEvent, w, cx| {
                if let InputEvent::PressEnter {
                    secondary: true, ..
                } = event
                {
                    this.commit(w, cx);
                }
            }),
        ];
        Self {
            repo,
            work: Rc::new(WorkingChanges::default()),
            has_head: true,
            selected: None,
            hunk: None,
            patch: PatchState::None,
            generation: 0,
            busy: false,
            list_focus: cx.focus_handle(),
            diff_scroll: UniformListScrollHandle::new(),
            files_scroll: ScrollHandle::new(),
            staged_scroll: ScrollHandle::new(),
            split_drag: None,
            summary,
            body,
            summary_empty: true,
            amend: false,
            draft: None,
            asking: None,
            asked: 0,
            before: None,
            planned: false,
            placeholder_lang: None,
            whole: false,
            big: false,
            file_view: FileView::None,
            stamp: None,
            whole_generation: 0,
            whole_scroll: UniformListScrollHandle::new(),
            whole_sub: None,
            block_edit: None,
            block_sub: None,
            moving: None,
            move_generation: 0,
            focus: cx.focus_handle(),
            _subscriptions: subscriptions,
        }
    }

    /// Lays the panel out large (files beside the diff) or not.
    pub fn set_big(&mut self, big: bool, cx: &mut Context<Self>) {
        self.big = big;
        if !big {
            // The side panel shows no blocks: the keys act on whole files.
            self.hunk = None;
            self.block_edit.take_if(|b| !b.dirty);
        }
        cx.notify();
    }

    pub fn focus_list(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.list_focus, cx);
    }

    /// All files in the order shown: the ones not staged first.
    fn entries(&self) -> Vec<(Area, &FileChange)> {
        self.work
            .unstaged
            .iter()
            .map(|f| (Area::Unstaged, f))
            .chain(self.work.staged.iter().map(|f| (Area::Staged, f)))
            .collect()
    }

    fn list(&self, area: Area) -> &[FileChange] {
        match area {
            Area::Staged => &self.work.staged,
            Area::Unstaged => &self.work.unstaged,
        }
    }

    fn selected_file(&self) -> Option<FileChange> {
        let sel = self.selected.as_ref()?;
        self.list(sel.area)
            .iter()
            .find(|f| f.path == sel.path)
            .cloned()
    }

    /// New changes read from the repository. The chosen file stays chosen
    /// if it is still there; otherwise the one in its place is chosen.
    pub fn set_work(
        &mut self,
        work: Rc<WorkingChanges>,
        has_head: bool,
        moved: bool,
        cx: &mut Context<Self>,
    ) {
        let old_index = self.selected.as_ref().and_then(|sel| {
            self.list(sel.area)
                .iter()
                .position(|f| f.path == sel.path)
                .map(|i| (sel.clone(), i))
        });
        self.work = work;
        self.has_head = has_head;
        if !has_head && self.amend {
            self.amend = false;
        }
        let next = match old_index {
            Some((sel, _)) if self.list(sel.area).iter().any(|f| f.path == sel.path) => Some(sel),
            Some((sel, i)) => {
                let same = self.list(sel.area);
                if let Some(f) = same.get(i.min(same.len().saturating_sub(1))) {
                    Some(Selected {
                        area: sel.area,
                        path: f.path.clone(),
                    })
                } else {
                    let other = match sel.area {
                        Area::Staged => Area::Unstaged,
                        Area::Unstaged => Area::Staged,
                    };
                    self.list(other)
                        .iter()
                        .find(|f| f.path == sel.path)
                        .or_else(|| self.list(other).first())
                        .map(|f| Selected {
                            area: other,
                            path: f.path.clone(),
                        })
                }
            }
            None => self.first_selection(),
        };
        let same_file = next == self.selected;
        self.selected = next;
        if !same_file {
            self.hunk = None;
            self.block_edit = None;
            self.file_view = FileView::None;
        }
        // Another file changed: this one's diff is the same, and reading it
        // runs `git`.
        let ready = matches!(self.patch, PatchState::Ready { .. });
        let as_read = self.stamp.is_some() && self.stamp == self.stamp_now();
        if moved || !same_file || !ready || !as_read {
            self.load_patch(same_file, cx);
        }
        self.load_whole(cx);
        cx.notify();
    }

    /// Tells whether the chosen file or what is staged was written since.
    /// `None` when that cannot be told.
    fn stamp_now(&self) -> Option<Stamp> {
        let of = |path: PathBuf| {
            let data = std::fs::metadata(path).ok()?;
            Some((data.modified().ok()?, data.len()))
        };
        let file = &self.selected.as_ref()?.path;
        // A linked worktree has its index elsewhere: always read again.
        let index = of(self.repo.join(".git").join("index"))?;
        Some((index, of(self.repo.join(file))))
    }

    fn first_selection(&self) -> Option<Selected> {
        self.entries().first().map(|(area, f)| Selected {
            area: *area,
            path: f.path.clone(),
        })
    }

    /// Chooses a file, after asking about unsaved edits of another one.
    fn select(&mut self, area: Area, path: String, window: &mut Window, cx: &mut Context<Self>) {
        let next = Some(Selected { area, path });
        if next == self.selected {
            return;
        }
        self.guard(window, cx, move |this, _, cx| {
            this.selected = next;
            this.hunk = None;
            this.block_edit = None;
            this.file_view = FileView::None;
            this.load_patch(false, cx);
            this.load_whole(cx);
            cx.notify();
        });
    }

    /// Reads the diff of the chosen file. `keep` leaves the current one on
    /// screen while reading (the same file, read again).
    fn load_patch(&mut self, keep: bool, cx: &mut Context<Self>) {
        self.generation += 1;
        let generation = self.generation;
        self.stamp = self.stamp_now();
        let (Some(file), Some(sel)) = (self.selected_file(), self.selected.clone()) else {
            self.patch = PatchState::None;
            return;
        };
        if !keep || !matches!(self.patch, PatchState::Ready { .. }) {
            self.patch = PatchState::Loading;
            self.diff_scroll.scroll_to_item(0, ScrollStrategy::Top);
        }
        let repo = self.repo.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { rumbo_core::patch::file_patch(&repo, &file, sel.area) })
                .await;
            this.update(cx, |this, cx| {
                if this.generation != generation {
                    return;
                }
                this.patch = match result {
                    Ok(patch) => {
                        let mut rows = Vec::new();
                        for (i, hunk) in patch.hunks().iter().enumerate() {
                            rows.push(Row::Hunk(i));
                            rows.extend(rumbo_diff::enrich(&hunk.lines).into_iter().map(Row::Line));
                        }
                        let count = patch.hunks().len();
                        if this.hunk.is_some_and(|h| h >= count) {
                            this.hunk = count.checked_sub(1);
                        }
                        PatchState::Ready {
                            patch: Rc::new(patch),
                            rows: Rc::new(rows),
                        }
                    }
                    Err(e) => PatchState::Failed(e.to_string()),
                };
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn move_selection(&mut self, step: isize, window: &mut Window, cx: &mut Context<Self>) {
        let entries = self.entries();
        if entries.is_empty() {
            return;
        }
        let current = self.selected.as_ref().and_then(|sel| {
            entries
                .iter()
                .position(|(a, f)| *a == sel.area && f.path == sel.path)
        });
        let next = match current {
            Some(i) => (i as isize + step).clamp(0, entries.len() as isize - 1) as usize,
            None => 0,
        };
        let (area, f) = entries[next];
        let path = f.path.clone();
        let (scroll, before) = match area {
            Area::Unstaged => (&self.files_scroll, 0),
            Area::Staged => (&self.staged_scroll, self.work.unstaged.len()),
        };
        scroll.scroll_to_item(next - before);
        self.select(area, path, window, cx);
    }

    // Writing.

    /// Runs a write operation, then reads the changes again. Ignored while
    /// another one is running.
    fn run(
        &mut self,
        error_title: &str,
        full: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
        work: impl FnOnce(PathBuf) -> Result<(), rumbo_core::Error> + Send + 'static,
    ) {
        if self.busy {
            return;
        }
        self.busy = true;
        cx.notify();
        let repo = self.repo.clone();
        let title = t(cx, error_title);
        spawn_op(
            window,
            cx,
            move || work(repo),
            move |this, result, window, cx| {
                this.busy = false;
                if let Err(e) = result {
                    show_error(window, title, &e, cx);
                }
                this.load_patch(true, cx);
                cx.emit(ChangesEvent::Changed { full });
                cx.notify();
            },
        );
    }

    /// Moves a file to the other list at once, as git will (the real lists
    /// replace these when git is done), and starts the animation.
    fn move_file(&mut self, from: Area, file: &FileChange) {
        let mut work = (*self.work).clone();
        let (src, dst) = match from {
            Area::Unstaged => (&mut work.unstaged, &mut work.staged),
            Area::Staged => (&mut work.staged, &mut work.unstaged),
        };
        let Some(index) = src.iter().position(|f| f.path == file.path) else {
            return;
        };
        let removed = src.remove(index);
        // A file changed again after staging is in both lists already.
        if !dst.iter().any(|f| f.path == file.path) {
            let mut moved = removed.clone();
            moved.kind = match (from, moved.kind) {
                (Area::Unstaged, ChangeKind::Untracked) => ChangeKind::Added,
                (Area::Staged, ChangeKind::Added) => ChangeKind::Untracked,
                (_, kind) => kind,
            };
            let at = dst.partition_point(|f| f.path < moved.path);
            dst.insert(at, moved);
        }
        self.move_generation += 1;
        self.moving = Some(Moving {
            path: file.path.clone(),
            from,
            from_index: index,
            file: removed,
            generation: self.move_generation,
        });
        self.work = Rc::new(work);
    }

    fn toggle_file(
        &mut self,
        area: Area,
        file: FileChange,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy {
            return;
        }
        if self.dirty_path().as_deref() == Some(file.path.as_str()) {
            // Git takes the file on disk, and the editor closes when the
            // file leaves its list: save or drop the edits first.
            return self.guard(w, cx, move |this, w, cx| {
                this.toggle_file(area, file, w, cx)
            });
        }
        self.move_file(area, &file);
        let files = vec![file];
        match area {
            Area::Unstaged => self.run("error-title-stage", false, w, cx, move |r| {
                write::stage(&r, &files)
            }),
            Area::Staged => self.run("error-title-unstage", false, w, cx, move |r| {
                write::unstage(&r, &files)
            }),
        }
    }

    fn toggle_hunk(&mut self, index: usize, w: &mut Window, cx: &mut Context<Self>) {
        let (PatchState::Ready { patch, .. }, Some(sel), Some(file)) =
            (&self.patch, self.selected.clone(), self.selected_file())
        else {
            return;
        };
        if file.kind == ChangeKind::Conflicted {
            return;
        }
        if patch.untracked {
            // A new file is one block: stage all of it.
            self.toggle_file(sel.area, file, w, cx);
            return;
        }
        let Some(bytes) = patch.hunk_patch(index) else {
            return;
        };
        let (action, title) = match sel.area {
            Area::Unstaged => (HunkAction::Stage, "error-title-stage"),
            Area::Staged => (HunkAction::Unstage, "error-title-unstage"),
        };
        self.run(title, false, w, cx, move |r| {
            write::apply_hunk(&r, &bytes, action)
        });
    }

    /// Space: stage or unstage the chosen block, or else the chosen file.
    fn on_toggle(&mut self, _: &ToggleStage, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(h) = self.hunk {
            self.toggle_hunk(h, w, cx);
        } else if let (Some(sel), Some(file)) = (self.selected.clone(), self.selected_file()) {
            self.toggle_file(sel.area, file, w, cx);
        }
    }

    pub fn stage_all(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.work.unstaged.is_empty() {
            return;
        }
        self.guard(w, cx, |this, w, cx| {
            this.run("error-title-stage", false, w, cx, |r| write::stage_all(&r))
        });
    }

    fn unstage_all(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let files = self.work.staged.clone();
        self.run("error-title-unstage", false, w, cx, move |r| {
            write::unstage(&r, &files)
        });
    }

    fn discard_file(&mut self, file: FileChange, w: &mut Window, cx: &mut Context<Self>) {
        let name = file.path.clone();
        let (title, body) = if file.kind == ChangeKind::Untracked {
            ("confirm-discard-new-title", "confirm-discard-new-body")
        } else {
            ("confirm-discard-file-title", "confirm-discard-file-body")
        };
        let title = ta(cx, title, [("file", name.into())]);
        let body = t(cx, body);
        let this = cx.entity().downgrade();
        confirm(w, title, body, t(cx, "discard"), true, cx, move |w, cx| {
            let files = vec![file.clone()];
            this.update(cx, |this, cx| {
                this.run("error-title-discard", false, w, cx, move |r| {
                    write::discard(&r, &files)
                })
            })
            .ok();
        });
    }

    /// The changes not staged that can be discarded (not the conflicted ones,
    /// which are resolved in the conflicts panel).
    fn discardable(&self) -> Vec<FileChange> {
        self.work
            .unstaged
            .iter()
            .filter(|f| f.kind != ChangeKind::Conflicted)
            .cloned()
            .collect()
    }

    /// Discards every change not staged, after asking. Staged changes stay.
    fn discard_all(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let files = self.discardable();
        if files.is_empty() || self.busy {
            return;
        }
        let body = ta(
            cx,
            "confirm-discard-all-body",
            [("count", files.len().into())],
        );
        let this = cx.entity().downgrade();
        confirm(
            w,
            t(cx, "confirm-discard-all-title"),
            body,
            t(cx, "discard"),
            true,
            cx,
            move |w, cx| {
                let files = files.clone();
                this.update(cx, |this, cx| {
                    this.run("error-title-discard", false, w, cx, move |r| {
                        write::discard(&r, &files)
                    })
                })
                .ok();
            },
        );
    }

    fn discard_hunk(&mut self, index: usize, w: &mut Window, cx: &mut Context<Self>) {
        let PatchState::Ready { patch, .. } = &self.patch else {
            return;
        };
        if patch.untracked {
            if let Some(file) = self.selected_file() {
                self.discard_file(file, w, cx);
            }
            return;
        }
        let Some(bytes) = patch.hunk_patch(index) else {
            return;
        };
        let this = cx.entity().downgrade();
        confirm(
            w,
            t(cx, "confirm-discard-hunk-title"),
            t(cx, "confirm-discard-hunk-body"),
            t(cx, "discard"),
            true,
            cx,
            move |w, cx| {
                let bytes = bytes.clone();
                this.update(cx, |this, cx| {
                    this.run("error-title-discard", false, w, cx, move |r| {
                        write::apply_hunk(&r, &bytes, HunkAction::Discard)
                    })
                })
                .ok();
            },
        );
    }

    /// Mod+Shift+Backspace: discard the chosen block or file, after asking.
    pub fn discard_selected(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let (Some(sel), Some(file)) = (self.selected.clone(), self.selected_file()) else {
            return;
        };
        if sel.area == Area::Staged {
            notify_info(w, t(cx, "discard-only-unstaged"), cx);
            return;
        }
        match self.hunk {
            Some(h) => self.discard_hunk(h, w, cx),
            None => self.discard_file(file, w, cx),
        }
    }

    // Commit.

    fn message(&self, cx: &App) -> (String, String) {
        (
            self.summary.read(cx).value().trim().to_string(),
            self.body.read(cx).value().trim().to_string(),
        )
    }

    /// Why the commit button is off, if it is.
    fn blocked(&self) -> Option<&'static str> {
        if self.amend && !self.has_head {
            Some("commit-no-head")
        } else if self.summary_empty {
            Some("commit-need-summary")
        } else if self.work.staged.is_empty() && !self.amend {
            Some("commit-need-staged")
        } else {
            None
        }
    }

    pub fn commit(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        if let Some(reason) = self.blocked() {
            notify_info(w, t(cx, reason), cx);
            return;
        }
        let (summary, body) = self.message(cx);
        let message = if body.is_empty() {
            summary.clone()
        } else {
            format!("{summary}\n\n{body}")
        };
        let amend = self.amend;
        self.busy = true;
        cx.notify();
        let repo = self.repo.clone();
        let title = t(cx, "error-title-commit");
        spawn_op(
            w,
            cx,
            move || write::commit(&repo, &message, amend),
            move |this, result, w, cx| {
                this.busy = false;
                match result {
                    Ok(_) => {
                        this.summary.update(cx, |s, cx| s.set_value("", w, cx));
                        this.body.update(cx, |s, cx| s.set_value("", w, cx));
                        this.summary_empty = true;
                        this.amend = false;
                        this.draft = None;
                        this.asking = None;
                        this.before = None;
                        let id = if amend {
                            "commit-amended"
                        } else {
                            "commit-done"
                        };
                        notify_ok(w, ta(cx, id, [("summary", summary.into())]), cx);
                    }
                    Err(e) => show_error(w, title, &e, cx),
                }
                cx.emit(ChangesEvent::Changed { full: true });
                cx.notify();
            },
        );
    }

    /// Mod+Shift+Enter: turns on "amend" (the message is filled in to
    /// review); pressed again, makes the amended commit.
    pub fn amend_shortcut(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.amend {
            self.commit(w, cx);
        } else {
            self.set_amend(true, w, cx);
            self.summary.update(cx, |s, cx| s.focus(w, cx));
        }
    }

    pub fn focus_summary(&self, w: &mut Window, cx: &mut App) {
        self.summary.update(cx, |s, cx| s.focus(w, cx));
    }

    fn set_amend(&mut self, on: bool, w: &mut Window, cx: &mut Context<Self>) {
        if on == self.amend || (on && !self.has_head) {
            return;
        }
        self.amend = on;
        self.asking = None;
        self.before = None;
        cx.notify();
        if on {
            self.draft = Some(self.message(cx));
            let repo = self.repo.clone();
            spawn_op(
                w,
                cx,
                move || rumbo_core::read::head_message(&repo),
                |this, result, w, cx| {
                    if !this.amend {
                        return;
                    }
                    if let Ok(Some(message)) = result {
                        this.set_message(split_message(&message), w, cx);
                    }
                },
            );
        } else if let Some(draft) = self.draft.take() {
            self.set_message(draft, w, cx);
        }
    }

    fn set_message(
        &mut self,
        (summary, body): (String, String),
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.summary_empty = summary.is_empty();
        self.summary.update(cx, |s, cx| s.set_value(summary, w, cx));
        self.body.update(cx, |s, cx| s.set_value(body, w, cx));
        cx.notify();
    }

    /// The plan was made, or is not wanted.
    pub fn plan_gone(&mut self, cx: &mut Context<Self>) {
        self.planned = false;
        cx.notify();
    }

    /// Asks the person's AI, once they agree to send it their changes.
    fn ask(&mut self, what: Ask, w: &mut Window, cx: &mut Context<Self>) {
        let Some(helper) = suggest::chosen(cx).filter(|_| self.asking.is_none()) else {
            return;
        };
        let weak = cx.entity().downgrade();
        // Later: with no question to ask, this panel is still being updated.
        w.defer(cx, move |w, cx| {
            suggest::agreed(helper, w, cx, move |w, cx| {
                weak.update(cx, |this, cx| this.send(helper, what, w, cx))
                    .ok();
            })
        });
    }

    fn send(&mut self, helper: Helper, what: Ask, w: &mut Window, cx: &mut Context<Self>) {
        if self.asking.is_some() {
            return;
        }
        self.asked += 1;
        let id = self.asked;
        self.asking = Some((id, what));
        cx.notify();
        let language = match crate::state::i18n(cx).lang() {
            rumbo_i18n::Lang::Es => "Spanish",
            rumbo_i18n::Lang::En => "English",
        };
        let at = suggest::Context::new(&self.repo, language, cx);
        let work = cx.background_executor().spawn(async move {
            match what {
                Ask::Message => suggest::message(helper, &at).map(Answer::Message),
                Ask::Plan => suggest::plan(helper, at).map(|p| Answer::Plan(Box::new(p))),
            }
        });
        cx.spawn_in(w, async move |this, cx| {
            let result = work.await;
            this.update_in(cx, |this, w, cx| {
                if this.asking != Some((id, what)) {
                    return;
                }
                this.asking = None;
                cx.notify();
                let name = [("name", helper.name().into())];
                let problem = match result {
                    Ok(Answer::Message(text)) => {
                        let old = this.message(cx);
                        this.before = (old != Default::default()).then_some(old);
                        return this.set_message(split_message(&text), w, cx);
                    }
                    Ok(Answer::Plan(plan)) => {
                        this.planned = true;
                        if plan.at.cards.failed {
                            notify_info(w, t(cx, "split-no-jira"), cx);
                        }
                        return cx.emit(ChangesEvent::Plan(plan));
                    }
                    Err(Failed::Nothing) => t(cx, "suggest-nothing"),
                    Err(Failed::NotNow) => t(cx, "split-not-now"),
                    Err(Failed::Late) => ta(cx, "suggest-late", name),
                    Err(Failed::Said(e)) => {
                        format!("{}\n{e}", ta(cx, "suggest-failed", name))
                    }
                };
                notify_info(w, problem, cx);
                // Signed out since, perhaps.
                suggest::look(true, cx);
            })
            .ok();
        })
        .detach();
    }

    /// The icons before the summary (organize, suggest) and, over it, the
    /// way back to what the person wrote; none when they turned them off or
    /// have no such program.
    fn render_suggest(&self, cx: &mut Context<Self>) -> Option<(Div, Option<Button>)> {
        let helper = suggest::chosen(cx)?;
        suggest::look(false, cx);
        let state = suggest::state(helper, cx);
        if self.amend || matches!(state, State::Unknown | State::Missing) {
            return None;
        }
        let ready = state == State::Ready;
        let asking = self.asking.map(|(_, what)| what);
        let off = !ready || asking.is_some() || self.busy || self.work.is_empty();
        let button = |what: Ask, cx: &mut Context<Self>| {
            let name = [("name", helper.name().into())];
            let (id, label, wait, about) = match what {
                Ask::Message => ("suggest", "suggest", "suggest-asking", "suggest-tip"),
                Ask::Plan => ("split", "split", "split-asking", "split-tip"),
            };
            let label = match what {
                _ if asking == Some(what) => wait,
                Ask::Plan if self.planned => "split-show",
                _ => label,
            };
            let tip = if !ready {
                {
                    let command = ("command", helper.sign_in().into());
                    ta(cx, "suggest-signed-out", [name[0].clone(), command])
                }
            } else if self.work.is_empty() {
                t(cx, "nothing-to-commit")
            } else {
                ta(cx, about, name)
            };
            // Only an icon: its name goes here.
            let label = t(cx, label);
            let tip = format!("{label}\n{tip}\n{}", t(cx, "suggest-change"));
            let icon = match what {
                Ask::Message => crate::icons::SUGGEST,
                Ask::Plan => crate::icons::BRANCH,
            };
            let theme = cx.theme();
            let (fg, bg, primary) = (theme.foreground, theme.background, theme.primary);
            // The other way round than the one beside it: white with a black
            // icon in the dark themes, black with a white one in the light.
            let inverted = ButtonCustomVariant::new(cx)
                .color(fg)
                .foreground(bg)
                .hover(bg.opacity(0.15))
                .active(bg.opacity(0.3));
            let radius = theme.radius;
            let waits = what == Ask::Plan && self.planned;
            let button = Button::new(id)
                .map(|b| match what {
                    Ask::Message => b.outline(),
                    Ask::Plan => b.custom(inverted),
                })
                .icon(icon)
                .accessibility_label(label)
                // As tall as the summary beside it.
                .small()
                .loading(asking == Some(what))
                .disabled(off)
                .on_click(cx.listener(move |this, _, w, cx| match what {
                    Ask::Plan if this.planned => cx.emit(ChangesEvent::ShowPlan),
                    _ => this.ask(what, w, cx),
                }));
            // Around it: a disabled button shows no tooltip.
            div()
                .flex_none()
                .relative()
                // The toolkit fills such a button with a faint tint only.
                .when(what == Ask::Plan, |d| {
                    d.rounded(radius)
                        .bg(fg.opacity(if off { 0.4 } else { 1.0 }))
                })
                .id(SharedString::from(format!("{id}-tip")))
                .child(button)
                // A proposal waits behind it.
                .when(waits, |d| {
                    d.child(
                        div()
                            .absolute()
                            .top(px(-3.0))
                            .right(px(-3.0))
                            .size(px(8.0))
                            .rounded_full()
                            .bg(primary),
                    )
                })
                .tooltip(move |w, cx| {
                    let tip = tip.clone();
                    Tooltip::element(move |_, _| div().max_w(px(320.0)).child(tip.clone()))
                        .build(w, cx)
                })
        };
        let (plan, message) = (button(Ask::Plan, cx), button(Ask::Message, cx));
        let undo = self.before.is_some().then(|| {
            Button::new("suggest-undo")
                .ghost()
                .xsmall()
                .label(t(cx, "suggest-undo"))
                .on_click(cx.listener(|this, _, w, cx| {
                    if let Some(old) = this.before.take() {
                        this.set_message(old, w, cx);
                    }
                }))
        });
        let icons = h_flex().flex_none().gap_1p5().child(plan).child(message);
        Some((icons, undo))
    }

    // Rendering.

    fn file_row(
        &self,
        area: Area,
        index: usize,
        file: &FileChange,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let dark = theme.is_dark();
        let (hover, active, muted_fg) =
            (theme.list_hover, theme.list_active, theme.muted_foreground);
        let color = change_color(file.kind, dark);
        let selected = self
            .selected
            .as_ref()
            .is_some_and(|s| s.area == area && s.path == file.path);
        let (dir, name) = match file.path.rsplit_once('/') {
            Some((d, n)) => (format!("{d}/"), n.to_string()),
            None => (String::new(), file.path.clone()),
        };
        let staged = area == Area::Staged;
        let id = (if staged { "staged" } else { "unstaged" }, index);
        let path = file.path.clone();
        let toggle_file = file.clone();
        let discard = file.clone();
        let (weak, history_path) = (cx.entity().downgrade(), file.path.clone());
        let tracked = file.kind != ChangeKind::Untracked && file.kind != ChangeKind::Added;
        h_flex()
            .id(id)
            .group("file-row")
            .pl_3()
            .pr_2()
            .h(px(FILE_ROW))
            .gap_2()
            .text_sm()
            .cursor_pointer()
            .when(selected, |d| d.bg(active))
            .when(!selected, |d| d.hover(move |s| s.bg(hover)))
            .on_click(cx.listener(move |this, _, w, cx| {
                this.focus_list(w, cx);
                this.select(area, path.clone(), w, cx);
            }))
            .child(
                Checkbox::new(("check", index + if staged { 0 } else { 1 << 20 }))
                    .xsmall()
                    .checked(staged)
                    .tooltip(t(cx, if staged { "unstage-file" } else { "stage-file" }))
                    .on_click(cx.listener(move |this, _: &bool, w, cx| {
                        this.toggle_file(area, toggle_file.clone(), w, cx)
                    })),
            )
            .child(
                div()
                    .flex_none()
                    .w(px(12.0))
                    .text_xs()
                    .font_weight(FontWeight::BOLD)
                    .text_color(color)
                    .child(change_letter(file.kind)),
            )
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .child(div().flex_none().child(name))
                    .child(
                        div()
                            .min_w_0()
                            .pl_2()
                            .truncate()
                            .text_xs()
                            .text_color(muted_fg)
                            .child(dir),
                    ),
            )
            .child(
                div()
                    .flex_none()
                    .text_xs()
                    .text_color(color)
                    .child(t(cx, change_label(file.kind))),
            )
            .when(staged || file.kind == ChangeKind::Conflicted, |d| {
                d.child(div().flex_none().w(px(22.0)))
            })
            .when(!staged && file.kind != ChangeKind::Conflicted, |d| {
                d.child(
                    div()
                        .flex_none()
                        .invisible()
                        .group_hover("file-row", |s| s.visible())
                        .when(selected, |d| d.visible())
                        .child(
                            Button::new(("discard", index))
                                .ghost()
                                .xsmall()
                                .icon(IconName::Undo2)
                                .tooltip(t(
                                    cx,
                                    if file.kind == ChangeKind::Untracked {
                                        "discard-new-file"
                                    } else {
                                        "discard-file"
                                    },
                                ))
                                .disabled(self.busy)
                                .on_click(cx.listener(move |this, _, w, cx| {
                                    cx.stop_propagation();
                                    this.discard_file(discard.clone(), w, cx)
                                })),
                        ),
                )
            })
            .when(!self.big, |d| {
                let (entity, path) = (cx.entity(), file.path.clone());
                let id = index + if staged { 0 } else { 1 << 20 };
                d.child(file_button(id, cx, move |window, cx| {
                    let focus = entity.update(cx, |this, cx| {
                        this.select(area, path.clone(), window, cx);
                        this.focus.clone()
                    });
                    open_large(&focus, window, cx);
                }))
            })
            .context_menu(move |menu, _, cx| {
                let (weak, path) = (weak.clone(), history_path.clone());
                menu.item(
                    PopupMenuItem::new(t(cx, "file-history"))
                        .disabled(!tracked)
                        .on_click(move |_, _, cx| {
                            let path = path.clone();
                            weak.update(cx, |_, cx| cx.emit(ChangesEvent::History(path)))
                                .ok();
                        }),
                )
            })
    }

    fn section_title(
        &self,
        area: Area,
        count: usize,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let muted_fg = cx.theme().muted_foreground;
        let (title, button) = match area {
            Area::Staged => ("changes-staged", "unstage-all"),
            Area::Unstaged => ("changes-unstaged", "stage-all"),
        };
        h_flex()
            .px_3()
            .pt_2()
            .pb_1()
            .gap_2()
            .child(
                div()
                    .flex_1()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(muted_fg)
                    .child(format!("{} · {count}", t(cx, title).to_uppercase())),
            )
            .when(
                area == Area::Unstaged && !self.discardable().is_empty(),
                |d| {
                    d.child(
                        Button::new("discard-all")
                            .ghost()
                            .xsmall()
                            .icon(Icon::new(crate::icons::DISCARD_ALL))
                            .tooltip(t(cx, "discard-all"))
                            .disabled(self.busy)
                            .on_click(cx.listener(|this, _, w, cx| this.discard_all(w, cx))),
                    )
                },
            )
            .when(count > 0, |d| {
                d.child(
                    Button::new(button)
                        .ghost()
                        .xsmall()
                        .label(t(cx, button))
                        .disabled(self.busy)
                        .on_click(cx.listener(move |this, _, w, cx| match area {
                            Area::Staged => this.unstage_all(w, cx),
                            Area::Unstaged => this.stage_all(w, cx),
                        })),
                )
            })
            .when(area == Area::Unstaged && !self.big, |d| {
                // Edits not saved must not stay hidden in the large view.
                d.children(self.is_dirty().then(|| self.save_controls(cx)).flatten())
                    .child(panel_tools(
                        self.whole,
                        &self.focus,
                        cx,
                        cx.listener(|this, whole: &bool, w, cx| this.set_whole(*whole, w, cx)),
                    ))
            })
    }

    /// The rows of one list, with the moving file growing in (when it
    /// arrived here) or a fading copy shrinking where it left (when it left
    /// from here).
    fn file_rows(
        &self,
        area: Area,
        files: &[FileChange],
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let animation = || Animation::new(MOVE_TIME).with_easing(gpui_kit::ease_in_out);
        let mut rows: Vec<AnyElement> = Vec::new();
        for (i, f) in files.iter().enumerate() {
            let row = self.file_row(area, i, f, cx);
            match &self.moving {
                Some(m) if m.path == f.path && m.from != area => rows.push(
                    div()
                        .overflow_hidden()
                        .child(row)
                        .with_animation(("file-in", m.generation as usize), animation(), |d, t| {
                            d.h(px(FILE_ROW * t)).opacity(t)
                        })
                        .into_any_element(),
                ),
                _ => rows.push(row.into_any_element()),
            }
        }
        if let Some(m) = self.moving.as_ref().filter(|m| m.from == area) {
            let theme = cx.theme();
            let color = change_color(m.file.kind, theme.is_dark());
            let ghost = div()
                .overflow_hidden()
                .child(
                    h_flex()
                        .pl_3()
                        .pr_2()
                        .h(px(FILE_ROW))
                        .gap_2()
                        .text_sm()
                        .child(div().flex_none().w(px(14.0)))
                        .child(
                            div()
                                .flex_none()
                                .w(px(12.0))
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(color)
                                .child(change_letter(m.file.kind)),
                        )
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .child(m.path.rsplit('/').next().unwrap_or_default().to_string()),
                        ),
                )
                .with_animation(("file-out", m.generation as usize), animation(), |d, t| {
                    d.h(px(FILE_ROW * (1.0 - t))).opacity(1.0 - t)
                })
                .into_any_element();
            rows.insert(m.from_index.min(rows.len()), ghost);
        }
        rows
    }

    fn render_files(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (muted_fg, border) = (theme.muted_foreground, theme.border);
        let empty_note = |text: String| {
            div()
                .px_3()
                .pb_2()
                .text_xs()
                .text_color(muted_fg)
                .child(text)
        };
        let work = self.work.clone();
        let mut pane = |area: Area, files: &[FileChange]| {
            let (id, list, none, scroll) = match area {
                Area::Unstaged => (
                    "unstaged-pane",
                    "unstaged-files",
                    "changes-none-unstaged",
                    &self.files_scroll,
                ),
                Area::Staged => (
                    "staged-pane",
                    "staged-files",
                    "changes-none-staged",
                    &self.staged_scroll,
                ),
            };
            v_flex()
                .id(id)
                .min_h(px(PANE_MIN))
                .overflow_hidden()
                .child(self.section_title(area, files.len(), cx))
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .relative()
                        .child(
                            div()
                                .id(list)
                                .size_full()
                                .overflow_y_scroll()
                                .track_scroll(scroll)
                                .when(files.is_empty(), |d| d.child(empty_note(t(cx, none))))
                                .children(self.file_rows(area, files, cx)),
                        )
                        .smooth_scrollbar(scroll),
                )
        };
        // What goes in the commit is below, next to the box that makes it.
        let above = pane(Area::Unstaged, &work.unstaged);
        let below = pane(Area::Staged, &work.staged);
        v_flex()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .border_b_1()
            .border_color(border)
            .child(above.flex_basis(relative(self.split(cx))).flex_shrink(1.0))
            .child(self.split_line(cx))
            .child(below.flex_1())
            .on_drag_move(cx.listener(Self::drag_split))
    }

    fn render_diff(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let muted_fg = theme.muted_foreground;
        let mono = theme.mono_font_family.clone();
        let message = |text: String| {
            div()
                .p_4()
                .text_sm()
                .text_color(muted_fg)
                .child(text)
                .into_any_element()
        };
        let (patch, rows) = match &self.patch {
            PatchState::None => return message(t(cx, "pick-file")),
            PatchState::Loading if !self.whole => return crate::skeletons::lines(10),
            PatchState::Failed(e) => return message(e.clone()),
            PatchState::Loading => (Rc::new(rumbo_core::patch::parse(b"")), Rc::new(Vec::new())),
            PatchState::Ready { patch, rows } => (patch.clone(), rows.clone()),
        };
        let file = self.selected_file();
        let area = self.selected.as_ref().map_or(Area::Unstaged, |s| s.area);
        let dark = theme.is_dark();
        let (added, removed) = patch.stats();
        let header = h_flex()
            .flex_none()
            .px_3()
            .py_1p5()
            .gap_2()
            .text_xs()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::MEDIUM)
                    .child(file.as_ref().map(|f| f.path.clone()).unwrap_or_default()),
            )
            .when_some(file.as_ref().and_then(|f| f.old_path.clone()), |d, old| {
                d.child(div().text_color(muted_fg).truncate().child(ta(
                    cx,
                    "renamed-from",
                    [("path", old.into())],
                )))
            })
            .child(
                div()
                    .text_color(change_color(ChangeKind::Added, dark))
                    .child(format!("+{added}")),
            )
            .child(
                div()
                    .text_color(change_color(ChangeKind::Deleted, dark))
                    .child(format!("−{removed}")),
            )
            .children(self.save_controls(cx))
            .child(mode_toggle(
                "changes-mode",
                self.whole,
                self.big,
                cx,
                cx.listener(|this, whole: &bool, w, cx| this.set_whole(*whole, w, cx)),
            ))
            .child(expand_button(
                "changes-expand",
                self.big,
                self.focus.clone(),
                cx,
            ));
        if self.whole {
            return self.render_whole(header.into_any_element(), cx);
        }
        let header = header.into_any_element();
        if self.block_edit.is_some() {
            return self.render_block_edit(header, cx);
        }
        let body = match &patch.body {
            PatchBody::Binary => Some(t(cx, "diff-binary")),
            PatchBody::TooLarge(n) => Some(ta(
                cx,
                "diff-too-large",
                [("size", format!("{:.1}", *n as f64 / 1_048_576.0).into())],
            )),
            PatchBody::Text(h) if h.is_empty() => Some(t(cx, "diff-same")),
            PatchBody::Text(_) => None,
        };
        if let Some(text) = body {
            return v_flex()
                .size_full()
                .child(header)
                .child(message(text))
                .into_any_element();
        }
        let conflicted = file
            .as_ref()
            .is_some_and(|f| f.kind == ChangeKind::Conflicted);
        let hunk = self.hunk;
        let busy = self.busy;
        let untracked = patch.untracked;
        let can_edit = self.blocks_editable();
        let entity = cx.entity().downgrade();
        let scroll = self.diff_scroll.clone();
        let list = uniform_list("change-diff", rows.len(), move |range, _, cx| {
            let theme = cx.theme();
            let (muted_fg, muted, active, hover) = (
                theme.muted_foreground,
                theme.muted,
                theme.list_active,
                theme.list_hover,
            );
            range
                .map(|i| match &rows[i] {
                    Row::Line(line) => diff_line(line, cx).into_any_element(),
                    Row::Hunk(h) => {
                        let h = *h;
                        let chosen = hunk == Some(h);
                        let header = patch.hunks()[h].header.clone();
                        let (select, toggle, discard, edit) = (
                            entity.clone(),
                            entity.clone(),
                            entity.clone(),
                            entity.clone(),
                        );
                        let staged = area == Area::Staged;
                        let tip = if untracked {
                            "new-file-whole"
                        } else if staged {
                            "unstage-hunk"
                        } else {
                            "stage-hunk"
                        };
                        h_flex()
                            .id(("hunk", h))
                            .group("hunk-row")
                            .h(px(DIFF_ROW))
                            .w_full()
                            .pl_2()
                            .pr_1()
                            .gap_2()
                            .bg(if chosen { active } else { muted.opacity(0.6) })
                            .when(!chosen, |d| d.hover(move |s| s.bg(hover)))
                            .cursor_pointer()
                            .on_click(move |_, w, cx| {
                                select
                                    .update(cx, |this, cx| {
                                        this.focus_list(w, cx);
                                        this.hunk =
                                            if this.hunk == Some(h) { None } else { Some(h) };
                                        cx.notify();
                                    })
                                    .ok();
                            })
                            .when(!conflicted, |d| {
                                d.child(
                                    Checkbox::new(("hunk-check", h))
                                        .xsmall()
                                        .checked(staged)
                                        .disabled(busy)
                                        .tooltip(crate::state::t(cx, tip))
                                        .on_click(move |_: &bool, w, cx| {
                                            toggle
                                                .update(cx, |this, cx| {
                                                    this.hunk = Some(h);
                                                    this.toggle_hunk(h, w, cx)
                                                })
                                                .ok();
                                        }),
                                )
                            })
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_color(muted_fg)
                                    .child(header),
                            )
                            .when(can_edit, |d| {
                                d.child(
                                    div()
                                        .flex_none()
                                        .invisible()
                                        .group_hover("hunk-row", |s| s.visible())
                                        .when(chosen, |d| d.visible())
                                        .child(
                                            Button::new(("edit-hunk", h))
                                                .ghost()
                                                .xsmall()
                                                .icon(Icon::new(crate::icons::EDIT))
                                                .tooltip(crate::state::t(cx, "edit-block"))
                                                .disabled(busy)
                                                .on_click(move |_, w, cx| {
                                                    cx.stop_propagation();
                                                    edit.update(cx, |this, cx| {
                                                        this.edit_block(h, w, cx)
                                                    })
                                                    .ok();
                                                }),
                                        ),
                                )
                            })
                            .when(!staged && !conflicted, |d| {
                                d.child(
                                    div()
                                        .flex_none()
                                        .invisible()
                                        .group_hover("hunk-row", |s| s.visible())
                                        .when(chosen, |d| d.visible())
                                        .child(
                                            Button::new(("discard-hunk", h))
                                                .ghost()
                                                .xsmall()
                                                .icon(IconName::Undo2)
                                                .tooltip(crate::state::t(cx, "discard-hunk"))
                                                .disabled(busy)
                                                .on_click(move |_, w, cx| {
                                                    cx.stop_propagation();
                                                    discard
                                                        .update(cx, |this, cx| {
                                                            this.discard_hunk(h, w, cx)
                                                        })
                                                        .ok();
                                                }),
                                        ),
                                )
                            })
                            .into_any_element()
                    }
                })
                .collect()
        })
        .track_scroll(&scroll)
        .size_full()
        .font_family(mono)
        .text_xs();
        v_flex()
            .size_full()
            .child(header)
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(list)
                    .smooth_scrollbar(&scroll),
            )
            .into_any_element()
    }

    fn render_commit_box(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (muted_fg, border, bg) = (theme.muted_foreground, theme.border, theme.sidebar);
        let blocked = self.blocked();
        let staged = self.work.staged.len();
        let label = if self.amend {
            t(cx, "commit-amend-button")
        } else if staged > 0 {
            ta(cx, "commit-button-count", [("count", staged.into())])
        } else {
            t(cx, "commit-button")
        };
        let hint = match blocked {
            Some(reason) if !(reason == "commit-need-summary" && staged == 0) => t(cx, reason),
            Some(_) => t(cx, "commit-need-staged"),
            None if self.amend => t(cx, "amend-hint"),
            None => ta(
                cx,
                "commit-hint",
                [("keys", shortcut_text(m!("enter")).into())],
            ),
        };
        let (suggest, undo) = self.render_suggest(cx).unzip();
        v_flex()
            .flex_none()
            .p_3()
            .gap_2()
            .bg(crate::glass::reading(bg, cx))
            .border_t_1()
            .border_color(border)
            .children(undo.flatten().map(|undo| h_flex().child(undo)))
            .child(
                h_flex().gap_2().children(suggest).child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(Input::new(&self.summary).small()),
                ),
            )
            .child(Textarea::new(&self.body))
            .child(
                Checkbox::new("amend")
                    .small()
                    .checked(self.amend)
                    .disabled(!self.has_head || self.busy)
                    .label(t(cx, "commit-amend"))
                    .on_click(cx.listener(|this, on: &bool, w, cx| this.set_amend(*on, w, cx))),
            )
            .child(
                h_flex()
                    .gap_3()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_xs()
                            .text_color(muted_fg)
                            .child(hint),
                    )
                    .child(
                        Button::new("commit")
                            .primary()
                            .small()
                            .icon(IconName::Check)
                            .label(if self.busy { t(cx, "working") } else { label })
                            .loading(self.busy)
                            .disabled(blocked.is_some() || self.busy)
                            .on_click(cx.listener(|this, _, w, cx| this.commit(w, cx))),
                    ),
            )
    }
}

/// How a key binding is written on this system: `Ctrl+Enter`, `⌘↩`.
pub fn shortcut_text(binding: &'static str) -> String {
    match binding {
        "up" => return "↑".into(),
        "down" => return "↓".into(),
        "alt-up" | "alt-down" => {
            let arrow = if binding == "alt-up" { "↑" } else { "↓" };
            let alt = shortcut_text("alt-a");
            // Kbd writes "Alt+A" or "⌥A": swap the letter for the arrow.
            return format!("{}{arrow}", alt.trim_end_matches('A'));
        }
        _ => {}
    }
    match Keystroke::parse(binding) {
        Ok(k) => gpui_kit::component::kbd::Kbd::format(&k),
        Err(_) => binding.to_string(),
    }
}

impl Render for ChangesPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.keep_split(cx);
        let lang = crate::state::i18n(cx).lang();
        if self.placeholder_lang != Some(lang) {
            self.placeholder_lang = Some(lang);
            let (a, b) = (t(cx, "commit-summary"), t(cx, "commit-description"));
            self.summary
                .update(cx, |s, cx| s.set_placeholder(a, window, cx));
            self.body
                .update(cx, |s, cx| s.set_placeholder(b, window, cx));
        }
        self.ensure_editors(window, cx);
        let theme = cx.theme();
        let (bg, fg, muted_fg) = (theme.background, theme.foreground, theme.muted_foreground);
        let border = theme.border;
        let total = rumbo_core::read::merged(&self.work).len();
        let header = h_flex()
            .flex_none()
            .gap_2()
            .px_4()
            .pt_3()
            .pb_2()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_base()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(fg)
                    .child(ta(cx, "uncommitted", [("count", total.into())])),
            )
            .child(
                Button::new("close-changes")
                    .ghost()
                    .xsmall()
                    .icon(IconName::Close)
                    .tooltip(t(cx, "close-panel"))
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(ChangesEvent::Close))),
            );
        if self.big && !self.work.is_empty() {
            // Large: files and the commit box on the left, the diff on the
            // right.
            return h_flex()
                .size_full()
                .bg(crate::glass::surface(bg, cx))
                .track_focus(&self.focus)
                .key_context("ChangesList")
                .on_action(cx.listener(Self::on_toggle))
                .child(
                    v_flex()
                        .flex_none()
                        .w(px(400.0))
                        .h_full()
                        .border_r_1()
                        .border_color(border)
                        .child(header)
                        .child(
                            v_flex()
                                .flex_1()
                                .min_h_0()
                                .track_focus(&self.list_focus)
                                .on_action(cx.listener(|this, _: &SelectPrev, w, cx| {
                                    this.move_selection(-1, w, cx)
                                }))
                                .on_action(cx.listener(|this, _: &SelectNext, w, cx| {
                                    this.move_selection(1, w, cx)
                                }))
                                .child(self.render_files(cx)),
                        )
                        .child(self.render_commit_box(cx)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .pt_2()
                        .child(self.render_diff(cx)),
                )
                .into_any_element();
        }
        let content: AnyElement = if self.work.is_empty() {
            div()
                .flex_1()
                .px_4()
                .text_sm()
                .text_color(muted_fg)
                .child(t(cx, "nothing-to-commit"))
                .into_any_element()
        } else {
            v_flex()
                .flex_1()
                .min_h_0()
                .key_context("ChangesList")
                .track_focus(&self.list_focus)
                .on_action(cx.listener(Self::on_toggle))
                .on_action(
                    cx.listener(|this, _: &SelectPrev, w, cx| this.move_selection(-1, w, cx)),
                )
                .on_action(cx.listener(|this, _: &SelectNext, w, cx| this.move_selection(1, w, cx)))
                .child(self.render_files(cx))
                .into_any_element()
        };
        v_flex()
            .size_full()
            .bg(crate::glass::surface(bg, cx))
            .track_focus(&self.focus)
            .child(header)
            .child(content)
            .child(self.render_commit_box(cx))
            .into_any_element()
    }
}
