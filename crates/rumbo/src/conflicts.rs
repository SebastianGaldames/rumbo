//! Right panel to resolve conflicts: the conflicted files and, for the
//! chosen file, each conflicted block with "mine" and "theirs" side by side.
//!
//! During a rebase git calls the branch being rebased onto "ours" and the
//! person's own commit "theirs"; here "mine" is always the person's side.

use std::path::PathBuf;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::dialog::DialogFooter;
use gpui_kit::component::input::{Textarea, TextareaState};
use gpui_kit::component::kbd::Kbd;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, IconName, Sizable as _, WindowExt as _, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use rumbo_core::conflict::{Block, Choice, ConflictFile, Part};
use rumbo_core::merge::{InProgress, Operation, Side};

use crate::changes::shortcut_text;
use crate::ops::{notify_ok, show_error, spawn_op};
use crate::smooth::SmoothScroll as _;
use crate::state::{t, ta};

/// Lines of a side shown at most.
const MAX_LINES: usize = 400;

pub enum ConflictsEvent {
    Close,
    /// Files were written or marked resolved: read the status again.
    Changed,
    /// Finish the merge or go on with the rebase.
    Continue,
    /// Cancel the operation.
    Abort,
}

/// The person's choice for a block, in their terms.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Pick {
    Mine,
    Theirs,
    Both,
}

enum FileState {
    None,
    Loading,
    Ready(ConflictFile),
    /// No conflict markers: a binary file, or one side deleted it.
    NoMarkers,
    Failed(String),
}

pub struct ConflictsPanel {
    repo: PathBuf,
    files: Vec<String>,
    state: Option<InProgress>,
    branch: Option<String>,
    selected: Option<String>,
    file: FileState,
    /// The chosen file's text as Rumbo last read or wrote it, to notice
    /// changes made outside.
    on_disk: String,
    /// The block the keyboard acts on.
    current: usize,
    scroll: ScrollHandle,
    files_scroll: ScrollHandle,
    busy: bool,
    generation: u64,
}

impl EventEmitter<ConflictsEvent> for ConflictsPanel {}

/// Message id naming the operation: "the merge", "the rebase"...
pub fn operation_key(state: Option<&InProgress>) -> &'static str {
    match state.map(|s| s.operation) {
        Some(Operation::Merge) => "merge",
        Some(Operation::Rebase) => "rebase",
        Some(Operation::CherryPick) => "cherry-pick",
        Some(Operation::Revert) => "revert",
        None => "stash",
    }
}

impl ConflictsPanel {
    pub fn new(repo: PathBuf) -> Self {
        Self {
            repo,
            files: Vec::new(),
            state: None,
            branch: None,
            selected: None,
            file: FileState::None,
            on_disk: String::new(),
            current: 0,
            scroll: ScrollHandle::new(),
            files_scroll: ScrollHandle::new(),
            busy: false,
            generation: 0,
        }
    }

    /// Updates the list of conflicted files and the operation.
    pub fn set_conflicts(
        &mut self,
        files: Vec<String>,
        state: Option<InProgress>,
        branch: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let same = self.files == files && self.state == state;
        self.files = files;
        self.state = state;
        self.branch = branch;
        let keep = self
            .selected
            .as_ref()
            .is_some_and(|s| self.files.contains(s));
        if !keep {
            match self.files.first().cloned() {
                Some(first) => self.select(first, cx),
                None => {
                    self.selected = None;
                    self.file = FileState::None;
                }
            }
        } else if !same
            && matches!(self.file, FileState::Failed(_))
            && let Some(s) = self.selected.clone()
        {
            self.select(s, cx);
        }
        cx.notify();
    }

    /// Mine is git's "ours" except during a rebase.
    fn mine_is_ours(&self) -> bool {
        !matches!(
            self.state.as_ref().map(|s| s.operation),
            Some(Operation::Rebase)
        )
    }

    fn select(&mut self, path: String, cx: &mut Context<Self>) {
        self.generation += 1;
        let generation = self.generation;
        self.selected = Some(path.clone());
        self.file = FileState::Loading;
        self.current = 0;
        let full = self.repo.join(&path);
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { std::fs::read(&full) })
                .await;
            this.update(cx, |this, cx| {
                if this.generation != generation {
                    return;
                }
                this.file = match result {
                    Ok(bytes) if bytes[..bytes.len().min(8000)].contains(&0) => {
                        FileState::NoMarkers
                    }
                    Ok(bytes) => match String::from_utf8(bytes) {
                        Ok(text) => {
                            let file = ConflictFile::parse(&text);
                            this.on_disk = text;
                            if file.blocks() == 0 {
                                FileState::NoMarkers
                            } else {
                                FileState::Ready(file)
                            }
                        }
                        // Another encoding: writing it back would spoil
                        // every accent in the file.
                        Err(_) => FileState::NoMarkers,
                    },
                    // Deleted on one side: nothing in the folder.
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => FileState::NoMarkers,
                    Err(e) => FileState::Failed(e.to_string()),
                };
                this.scroll.scroll_to_item(0);
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn file_mut(&mut self) -> Option<&mut ConflictFile> {
        match &mut self.file {
            FileState::Ready(f) => Some(f),
            _ => None,
        }
    }

    /// Resolves block `index` and writes the file.
    fn resolve(&mut self, index: usize, choice: Choice, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(file) = self.file_mut() else {
            return;
        };
        file.resolve(index, choice);
        self.after_change(w, cx);
        // Go on to the next block still to resolve.
        if let FileState::Ready(file) = &self.file
            && let Some(next) = file
                .block_list()
                .enumerate()
                .skip(index)
                .chain(file.block_list().enumerate().take(index))
                .find(|(_, b)| b.resolution.is_none())
                .map(|(i, _)| i)
        {
            self.current = next;
            self.scroll.scroll_to_item(next);
        }
    }

    fn pick(&mut self, index: usize, pick: Pick, w: &mut Window, cx: &mut Context<Self>) {
        let mine_is_ours = self.mine_is_ours();
        let choice = match (pick, mine_is_ours) {
            (Pick::Mine, true) | (Pick::Theirs, false) => Choice::Ours,
            (Pick::Theirs, true) | (Pick::Mine, false) => Choice::Theirs,
            (Pick::Both, true) => Choice::Both,
            (Pick::Both, false) => Choice::BothTheirsFirst,
        };
        self.resolve(index, choice, w, cx);
    }

    fn undo(&mut self, index: usize, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        if let Some(file) = self.file_mut() {
            file.unresolve(index);
            self.current = index;
            self.after_change(w, cx);
        }
    }

    /// Text from an editor with the file's own line endings.
    fn with_file_endings(&self, text: &str) -> String {
        let text = text.replace("\r\n", "\n");
        if self.on_disk.contains("\r\n") {
            text.replace('\n', "\r\n")
        } else {
            text
        }
    }

    /// Writes the file; once no block is left, marks it resolved.
    fn after_change(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let (Some(path), FileState::Ready(file)) = (self.selected.clone(), &self.file) else {
            return;
        };
        let text = file.render();
        let done = file.pending() == 0;
        self.write(path, text, done, w, cx);
        cx.notify();
    }

    fn write(
        &mut self,
        path: String,
        text: String,
        resolve: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let repo = self.repo.clone();
        let name = path.clone();
        let expected = std::mem::replace(&mut self.on_disk, text.clone());
        let changed = t(cx, "conflict-changed");
        self.busy = true;
        spawn_op(
            w,
            cx,
            move || {
                // Edited in another program meanwhile: that work stays.
                let now = std::fs::read(repo.join(&path)).unwrap_or_default();
                if now != expected.as_bytes() {
                    return Err(rumbo_core::Error::Read(changed));
                }
                std::fs::write(repo.join(&path), text)
                    .map_err(|e| rumbo_core::Error::Git(e.to_string()))?;
                if resolve {
                    rumbo_core::merge::mark_resolved(&repo, &path)?;
                }
                Ok(())
            },
            move |this, result, w, cx| {
                this.busy = false;
                match result {
                    Ok(()) if resolve => {
                        notify_ok(
                            w,
                            ta(cx, "conflict-file-resolved", [("name", name.into())]),
                            cx,
                        );
                        cx.emit(ConflictsEvent::Changed);
                    }
                    Ok(()) => {}
                    Err(e) => {
                        show_error(w, t(cx, "error-title-conflict"), &e, cx);
                        // Show the file as it is now.
                        if this.selected.as_ref() == Some(&name) {
                            this.select(name, cx);
                        }
                    }
                }
                cx.notify();
            },
        );
    }

    /// Resolves the whole file with one side's version.
    fn take_whole(&mut self, mine: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = self.selected.clone() else {
            return;
        };
        let side = if mine == self.mine_is_ours() {
            Side::Ours
        } else {
            Side::Theirs
        };
        self.run_on_file(
            path,
            move |repo, path| rumbo_core::merge::take_side(repo, path, side),
            w,
            cx,
        );
    }

    fn mark_resolved(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(path) = self.selected.clone() {
            self.run_on_file(path, rumbo_core::merge::mark_resolved, w, cx);
        }
    }

    fn run_on_file(
        &mut self,
        path: String,
        op: impl FnOnce(&std::path::Path, &str) -> Result<(), rumbo_core::Error> + Send + 'static,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let repo = self.repo.clone();
        let name = path.clone();
        self.busy = true;
        spawn_op(
            w,
            cx,
            move || op(&repo, &path),
            move |this, result, w, cx| {
                this.busy = false;
                match result {
                    Ok(()) => {
                        notify_ok(
                            w,
                            ta(cx, "conflict-file-resolved", [("name", name.into())]),
                            cx,
                        );
                        cx.emit(ConflictsEvent::Changed);
                    }
                    Err(e) => show_error(w, t(cx, "error-title-conflict"), &e, cx),
                }
                cx.notify();
            },
        );
    }

    /// Opens an editor for block `index` (or, with `None`, the whole file).
    fn edit(&mut self, index: Option<usize>, w: &mut Window, cx: &mut Context<Self>) {
        let FileState::Ready(file) = &self.file else {
            return;
        };
        let mine_is_ours = self.mine_is_ours();
        let text = match index {
            Some(i) => {
                let Some(block) = file.block_list().nth(i) else {
                    return;
                };
                let (mine, theirs) = sides(block, mine_is_ours);
                let mut t = block.resolution.clone().unwrap_or_else(|| {
                    let mut both = mine.to_string();
                    if !both.is_empty() && !both.ends_with('\n') {
                        both.push('\n');
                    }
                    both.push_str(theirs);
                    both
                });
                if t.ends_with('\n') {
                    t.pop();
                    if t.ends_with('\r') {
                        t.pop();
                    }
                }
                t
            }
            None => file.render(),
        };
        let title = match index {
            Some(i) => ta(cx, "conflict-edit-block-title", [("n", (i + 1).into())]),
            None => ta(
                cx,
                "conflict-edit-file-title",
                [("name", self.selected.clone().unwrap_or_default().into())],
            ),
        };
        let hint = t(
            cx,
            if index.is_some() {
                "conflict-edit-block-hint"
            } else {
                "conflict-edit-file-hint"
            },
        );
        let editor = cx.new(|cx| {
            let mut state = TextareaState::new(w, cx);
            state.set_value(text, w, cx);
            state
        });
        let (save, cancel) = (t(cx, "save"), t(cx, "cancel"));
        let weak = cx.entity().downgrade();
        let first = std::cell::Cell::new(true);
        crate::glass::open_dialog(w, cx, move |dialog, w, cx| {
            if first.replace(false) {
                editor.update(cx, |s, cx| s.focus(w, cx));
            }
            let mono = cx.theme().mono_font_family.clone();
            let muted_fg = cx.theme().muted_foreground;
            let (editor_ok, weak) = (editor.clone(), weak.clone());
            dialog
                .w(px(760.0))
                .title(SharedString::from(title.clone()))
                .child(
                    v_flex()
                        .gap_2()
                        .child(div().text_xs().text_color(muted_fg).child(hint.clone()))
                        .child(
                            Textarea::new(&editor)
                                .h(px(if index.is_some() { 260.0 } else { 440.0 }))
                                .font_family(mono)
                                .text_xs(),
                        ),
                )
                .footer(
                    DialogFooter::new()
                        .child(
                            Button::new("dialog-cancel")
                                .outline()
                                .label(cancel.clone())
                                .on_click(|_, window, cx| window.close_dialog(cx)),
                        )
                        .child(
                            Button::new("edit-save")
                                .primary()
                                .label(save.clone())
                                .on_click(move |_, w, cx| {
                                    let value = editor_ok.read(cx).value().to_string();
                                    w.close_dialog(cx);
                                    weak.update(cx, |this, cx| this.save_edit(index, value, w, cx))
                                        .ok();
                                }),
                        ),
                )
        });
    }

    fn save_edit(
        &mut self,
        index: Option<usize>,
        value: String,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match index {
            Some(i) => {
                let text = self.with_file_endings(&value);
                self.resolve(i, Choice::Text(text), w, cx)
            }
            None => {
                let Some(path) = self.selected.clone() else {
                    return;
                };
                let value = self.with_file_endings(&value);
                let parsed = ConflictFile::parse(&value);
                let done = parsed.blocks() == 0;
                self.file = if done {
                    FileState::NoMarkers
                } else {
                    FileState::Ready(parsed)
                };
                self.current = 0;
                self.write(path, value, done, w, cx);
            }
        }
    }

    /// Moves to the previous or next block, across files.
    pub fn step(&mut self, step: isize, cx: &mut Context<Self>) {
        let blocks = match &self.file {
            FileState::Ready(f) => f.blocks(),
            _ => 0,
        };
        let next = self.current as isize + step;
        if blocks > 0 && next >= 0 && (next as usize) < blocks {
            self.current = next as usize;
            self.scroll.scroll_to_item(self.current);
            cx.notify();
            return;
        }
        // Past the ends: the next or previous file.
        let Some(at) = self
            .selected
            .as_ref()
            .and_then(|s| self.files.iter().position(|f| f == s))
        else {
            return;
        };
        let n = self.files.len() as isize;
        if n <= 1 {
            return;
        }
        let other = (at as isize + step.signum()).rem_euclid(n) as usize;
        let path = self.files[other].clone();
        self.select(path, cx);
    }

    /// Applies a choice to the block the keyboard is on.
    pub fn pick_current(&mut self, pick: Pick, w: &mut Window, cx: &mut Context<Self>) {
        let index = self.current;
        let open = match &self.file {
            FileState::Ready(f) => f
                .block_list()
                .nth(index)
                .is_some_and(|b| b.resolution.is_none()),
            _ => false,
        };
        if open && !self.busy {
            self.pick(index, pick, w, cx);
        }
    }

    // Rendering.

    fn side_labels(&self, block: &Block, cx: &App) -> (String, String) {
        let op = self.state.as_ref().map(|s| s.operation);
        let subject = self.state.as_ref().and_then(|s| s.subject.clone());
        let label = |l: &str| (!l.is_empty() && l != "HEAD").then(|| l.to_string());
        match op {
            Some(Operation::Rebase) => (
                subject.unwrap_or_else(|| t(cx, "conflict-your-commit")),
                label(&block.ours_label).unwrap_or_else(|| t(cx, "conflict-onto")),
            ),
            Some(Operation::Merge) => {
                let remote = self.state.as_ref().is_some_and(|s| s.from_remote);
                let theirs = subject
                    .or_else(|| label(&block.theirs_label))
                    .unwrap_or_default();
                (
                    self.branch.clone().unwrap_or_else(|| "HEAD".into()),
                    if remote {
                        ta(cx, "conflict-remote-branch", [("name", theirs.into())])
                    } else {
                        theirs
                    },
                )
            }
            Some(_) => (
                self.branch.clone().unwrap_or_else(|| "HEAD".into()),
                label(&block.theirs_label).unwrap_or_default(),
            ),
            None => (t(cx, "conflict-folder"), t(cx, "conflict-stash")),
        }
    }

    fn render_side(
        &self,
        title: String,
        source: String,
        text: &str,
        tint: Hsla,
        cx: &App,
    ) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (muted_fg, border) = (theme.muted_foreground, theme.border);
        let mono = theme.mono_font_family.clone();
        let lines: Vec<String> = text
            .lines()
            .take(MAX_LINES)
            .map(|l| l.replace('\t', "    "))
            .collect();
        let more = text.lines().count().saturating_sub(MAX_LINES);
        v_flex()
            .flex_1()
            .min_w_0()
            .rounded_md()
            .border_1()
            .border_color(border)
            .overflow_hidden()
            .child(
                h_flex()
                    .px_2()
                    .py_1()
                    .gap_1p5()
                    .bg(tint.opacity(0.14))
                    .text_xs()
                    .child(
                        div()
                            .flex_none()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tint)
                            .child(title),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_color(muted_fg)
                            .child(source),
                    ),
            )
            .child(
                v_flex()
                    .px_2()
                    .py_1()
                    .bg(tint.opacity(0.05))
                    .font_family(mono)
                    .text_xs()
                    .when(lines.is_empty(), |d| {
                        d.child(
                            div()
                                .italic()
                                .text_color(muted_fg)
                                .child(t(cx, "conflict-side-empty")),
                        )
                    })
                    .children(lines.into_iter().map(|l| {
                        div()
                            .min_h(px(16.0))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .child(l)
                    }))
                    .when(more > 0, |d| {
                        d.child(div().text_color(muted_fg).child(ta(
                            cx,
                            "diff-skipped",
                            [("count", more.into())],
                        )))
                    }),
            )
    }

    fn render_block(
        &self,
        index: usize,
        total: usize,
        block: &Block,
        before: Option<&str>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let dark = theme.is_dark();
        let (muted_fg, border, accent_border, bg) = (
            theme.muted_foreground,
            theme.border,
            theme.ring,
            theme.background,
        );
        let mono = theme.mono_font_family.clone();
        let current = index == self.current;
        let mine_tint = crate::theme::base_blue(dark);
        let theirs_tint = crate::theme::slot_color(rumbo_graph::Slot::Branch(2), dark);
        let (mine, theirs) = sides(block, self.mine_is_ours());
        let (mine_source, theirs_source) = self.side_labels(block, cx);
        // The last lines before the block, for orientation.
        let context: Vec<String> = before
            .map(|b| {
                let lines: Vec<&str> = b.lines().collect();
                lines[lines.len().saturating_sub(2)..]
                    .iter()
                    .map(|l| l.replace('\t', "    "))
                    .collect()
            })
            .unwrap_or_default();
        let busy = self.busy;
        let key = |k: &'static str| Kbd::label(shortcut_text(k));
        let header = h_flex().gap_2().text_xs().child(
            div()
                .flex_1()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(muted_fg)
                .child(ta(
                    cx,
                    "conflict-block",
                    [("n", (index + 1).into()), ("total", total.into())],
                )),
        );
        let body: AnyElement =
            match &block.resolution {
                Some(text) => {
                    let lines: Vec<String> = text.lines().take(8).map(str::to_string).collect();
                    let more = text.lines().count().saturating_sub(8);
                    v_flex()
                        .gap_1()
                        .child(
                            h_flex()
                                .gap_2()
                                .child(
                                    div()
                                        .flex_1()
                                        .text_sm()
                                        .text_color(crate::theme::change_color(
                                            rumbo_core::ChangeKind::Added,
                                            dark,
                                        ))
                                        .child(t(cx, "conflict-resolved")),
                                )
                                .child(
                                    Button::new(("undo", index))
                                        .ghost()
                                        .xsmall()
                                        .icon(IconName::Undo2)
                                        .label(t(cx, "conflict-undo"))
                                        .disabled(busy)
                                        .on_click(cx.listener(move |this, _, w, cx| {
                                            this.undo(index, w, cx)
                                        })),
                                ),
                        )
                        .child(
                            v_flex()
                                .px_2()
                                .py_1()
                                .rounded_md()
                                .border_1()
                                .border_color(border)
                                .font_family(mono.clone())
                                .text_xs()
                                .text_color(muted_fg)
                                .when(lines.is_empty(), |d| {
                                    d.child(div().italic().child(t(cx, "conflict-side-empty")))
                                })
                                .children(
                                    lines.into_iter().map(|l| {
                                        div().whitespace_nowrap().overflow_hidden().child(l)
                                    }),
                                )
                                .when(more > 0, |d| d.child(format!("…  +{more}"))),
                        )
                        .into_any_element()
                }
                None => v_flex()
                    .gap_2()
                    .child(
                        h_flex()
                            .items_start()
                            .gap_2()
                            .child(self.render_side(
                                t(cx, "conflict-mine"),
                                mine_source,
                                mine,
                                mine_tint,
                                cx,
                            ))
                            .child(self.render_side(
                                t(cx, "conflict-theirs"),
                                theirs_source,
                                theirs,
                                theirs_tint,
                                cx,
                            )),
                    )
                    .child(
                        h_flex()
                            .gap_1p5()
                            .flex_wrap()
                            .child(
                                Button::new(("mine", index))
                                    .small()
                                    .outline()
                                    .label(t(cx, "conflict-use-mine"))
                                    .when(current, |b| b.child(key("alt-1")))
                                    .disabled(busy)
                                    .on_click(cx.listener(move |this, _, w, cx| {
                                        this.pick(index, Pick::Mine, w, cx)
                                    })),
                            )
                            .child(
                                Button::new(("theirs", index))
                                    .small()
                                    .outline()
                                    .label(t(cx, "conflict-use-theirs"))
                                    .when(current, |b| b.child(key("alt-2")))
                                    .disabled(busy)
                                    .on_click(cx.listener(move |this, _, w, cx| {
                                        this.pick(index, Pick::Theirs, w, cx)
                                    })),
                            )
                            .child(
                                Button::new(("both", index))
                                    .small()
                                    .outline()
                                    .label(t(cx, "conflict-use-both"))
                                    .when(current, |b| b.child(key("alt-3")))
                                    .disabled(busy)
                                    .on_click(cx.listener(move |this, _, w, cx| {
                                        this.pick(index, Pick::Both, w, cx)
                                    })),
                            )
                            .child(
                                Button::new(("edit", index))
                                    .small()
                                    .ghost()
                                    .icon(IconName::SquareTerminal)
                                    .label(t(cx, "conflict-edit"))
                                    .disabled(busy)
                                    .on_click(cx.listener(move |this, _, w, cx| {
                                        this.edit(Some(index), w, cx)
                                    })),
                            ),
                    )
                    .into_any_element(),
            };
        v_flex()
            .id(("block", index))
            .mx_3()
            .mb_3()
            .p_2p5()
            .gap_2()
            .rounded_lg()
            .border_1()
            .border_color(if current { accent_border } else { border })
            .bg(crate::glass::reading(bg, cx))
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| {
                this.current = index;
                cx.notify();
            }))
            .child(header)
            .when(!context.is_empty() && block.resolution.is_none(), |d| {
                d.child(
                    v_flex()
                        .font_family(mono.clone())
                        .text_xs()
                        .text_color(muted_fg.opacity(0.8))
                        .children(
                            context
                                .into_iter()
                                .map(|l| div().whitespace_nowrap().overflow_hidden().child(l)),
                        ),
                )
            })
            .child(body)
    }

    fn render_file_list(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let dark = theme.is_dark();
        let (hover, active, muted_fg) =
            (theme.list_hover, theme.list_active, theme.muted_foreground);
        let color = crate::theme::change_color(rumbo_core::ChangeKind::Conflicted, dark);
        let rows: Vec<_> = self
            .files
            .iter()
            .enumerate()
            .map(|(i, path)| {
                let selected = self.selected.as_deref() == Some(path.as_str());
                let (dir, name) = match path.rsplit_once('/') {
                    Some((d, n)) => (format!("{d}/"), n.to_string()),
                    None => (String::new(), path.clone()),
                };
                let target = path.clone();
                h_flex()
                    .id(("conflict-file", i))
                    .px_4()
                    .h(px(26.0))
                    .gap_2()
                    .text_sm()
                    .cursor_pointer()
                    .when(selected, |d| d.bg(active))
                    .when(!selected, |d| d.hover(move |s| s.bg(hover)))
                    .on_click(cx.listener(move |this, _, _, cx| this.select(target.clone(), cx)))
                    .child(
                        div()
                            .flex_none()
                            .w(px(14.0))
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .text_color(color)
                            .child("C"),
                    )
                    .child(div().flex_none().child(name))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_xs()
                            .text_color(muted_fg)
                            .child(dir),
                    )
            })
            .collect();
        div()
            .relative()
            .flex_none()
            .max_h(px(150.0))
            .child(
                v_flex()
                    .id("conflict-files")
                    .max_h(px(150.0))
                    .overflow_y_scroll()
                    .track_scroll(&self.files_scroll)
                    .pb_1()
                    .children(rows),
            )
            .smooth_scrollbar(&self.files_scroll)
    }

    fn render_file(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let (muted_fg, danger, border) = (theme.muted_foreground, theme.danger, theme.border);
        let busy = self.busy;
        let message = |text: String| {
            div()
                .px_4()
                .py_3()
                .text_sm()
                .text_color(muted_fg)
                .child(text)
        };
        let whole = |cx: &mut Context<Self>, markers: bool| {
            h_flex()
                .flex_none()
                .px_4()
                .py_2()
                .gap_1p5()
                .flex_wrap()
                .border_b_1()
                .border_color(border)
                .child(
                    Button::new("whole-mine")
                        .xsmall()
                        .ghost()
                        .label(t(cx, "conflict-whole-mine"))
                        .disabled(busy)
                        .on_click(cx.listener(|this, _, w, cx| this.take_whole(true, w, cx))),
                )
                .child(
                    Button::new("whole-theirs")
                        .xsmall()
                        .ghost()
                        .label(t(cx, "conflict-whole-theirs"))
                        .disabled(busy)
                        .on_click(cx.listener(|this, _, w, cx| this.take_whole(false, w, cx))),
                )
                .when(markers, |d| {
                    d.child(
                        Button::new("whole-edit")
                            .xsmall()
                            .ghost()
                            .label(t(cx, "conflict-edit-file"))
                            .disabled(busy)
                            .on_click(cx.listener(|this, _, w, cx| this.edit(None, w, cx))),
                    )
                })
                .when(!markers, |d| {
                    d.child(
                        Button::new("whole-resolved")
                            .xsmall()
                            .ghost()
                            .label(t(cx, "conflict-mark-resolved"))
                            .disabled(busy)
                            .on_click(cx.listener(|this, _, w, cx| this.mark_resolved(w, cx))),
                    )
                })
        };
        match &self.file {
            FileState::None if self.files.is_empty() => message(t(
                cx,
                &format!("banner-ready-{}", operation_key(self.state.as_ref())),
            ))
            .into_any_element(),
            FileState::None => message(t(cx, "conflict-pick-file")).into_any_element(),
            FileState::Loading => crate::skeletons::lines(10),
            FileState::Failed(e) => div()
                .px_4()
                .text_sm()
                .text_color(danger)
                .child(e.clone())
                .into_any_element(),
            FileState::NoMarkers => v_flex()
                .child(whole(cx, false))
                .child(message(t(cx, "conflict-no-markers")))
                .into_any_element(),
            FileState::Ready(file) => {
                let total = file.blocks();
                let pending = file.pending();
                let mut blocks = Vec::new();
                let mut before: Option<&str> = None;
                let mut i = 0;
                for part in &file.parts {
                    match part {
                        Part::Text(t) => before = Some(t),
                        Part::Conflict(b) => {
                            blocks.push(
                                self.render_block(i, total, b, before.take(), cx)
                                    .into_any_element(),
                            );
                            i += 1;
                        }
                    }
                }
                v_flex()
                    .size_full()
                    .child(whole(cx, true))
                    .child(
                        div()
                            .px_4()
                            .py_1p5()
                            .text_xs()
                            .text_color(muted_fg)
                            .child(ta(
                                cx,
                                "conflict-pending-blocks",
                                [("count", pending.into()), ("total", total.into())],
                            )),
                    )
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .min_h_0()
                            .child(
                                v_flex()
                                    .id("conflict-blocks")
                                    .size_full()
                                    .overflow_y_scroll()
                                    .track_scroll(&self.scroll)
                                    .children(blocks),
                            )
                            .smooth_scrollbar(&self.scroll),
                    )
                    .into_any_element()
            }
        }
    }
}

/// Mine and theirs of a block.
fn sides(block: &Block, mine_is_ours: bool) -> (&str, &str) {
    if mine_is_ours {
        (&block.ours, &block.theirs)
    } else {
        (&block.theirs, &block.ours)
    }
}

impl Render for ConflictsPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let (bg, fg, muted_fg, border) = (
            theme.background,
            theme.foreground,
            theme.muted_foreground,
            theme.border,
        );
        let op = operation_key(self.state.as_ref());
        let files = self.files.len();
        let header = h_flex()
            .flex_none()
            .items_start()
            .gap_2()
            .px_4()
            .pt_3()
            .pb_1()
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_base()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(fg)
                            .child(t(cx, "conflicts-title")),
                    )
                    .child(div().text_xs().text_color(muted_fg).child(if files == 0 {
                        t(cx, "conflicts-none-left")
                    } else {
                        ta(cx, "conflicts-files-left", [("count", files.into())])
                    })),
            )
            .child(
                Button::new("close-conflicts")
                    .ghost()
                    .xsmall()
                    .icon(IconName::Close)
                    .tooltip(t(cx, "close-panel"))
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(ConflictsEvent::Close))),
            );
        let has_op = self.state.is_some();
        let buttons = h_flex().gap_2().justify_end();
        let footer = v_flex()
            .flex_none()
            .px_4()
            .py_2()
            .gap_1p5()
            .border_t_1()
            .border_color(border)
            .child(
                div().text_xs().text_color(muted_fg).child(ta(
                    cx,
                    "conflict-keys",
                    [
                        (
                            "move",
                            format!("{} {}", shortcut_text("alt-up"), shortcut_text("alt-down"))
                                .into(),
                        ),
                        (
                            "pick",
                            format!(
                                "{} {} {}",
                                shortcut_text("alt-1"),
                                shortcut_text("alt-2"),
                                shortcut_text("alt-3")
                            )
                            .into(),
                        ),
                    ],
                )),
            )
            .child(
                buttons
                    .child(
                        Button::new("conflicts-abort")
                            .small()
                            .ghost()
                            .label(t(cx, &format!("abort-{op}")))
                            .disabled(self.busy || (!has_op && files == 0))
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(ConflictsEvent::Abort))),
                    )
                    .when(has_op, |d| {
                        d.child(
                            Button::new("conflicts-continue")
                                .small()
                                .primary()
                                .label(t(cx, &format!("continue-{op}")))
                                .disabled(self.busy || files > 0)
                                .on_click(
                                    cx.listener(|_, _, _, cx| cx.emit(ConflictsEvent::Continue)),
                                ),
                        )
                    }),
            );
        v_flex()
            .size_full()
            .bg(crate::glass::surface(bg, cx))
            .child(header)
            .child(self.render_file_list(cx))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .border_t_1()
                    .border_color(border)
                    .child(self.render_file(cx)),
            )
            .child(footer)
    }
}
