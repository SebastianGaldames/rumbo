//! Editing uncommitted files in the changes panel: the whole file as an
//! editor ("whole file"), or one block at a time ("changes only"). Saving
//! writes the file with its own line endings; the watcher then refreshes
//! the diff and the staging lists.

use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Editor, EditorState, InputEvent};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{ActiveTheme as _, Disableable as _, Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use rumbo_core::edit::{self, EditError, TextFile};
use rumbo_core::patch::Area;
use rumbo_core::{ChangeKind, FileChange, FileDiff};
use rumbo_diff::{Kind, Row as DiffRow};

use super::{ChangesEvent, ChangesPanel, Selected};
use crate::detail::{DIFF_ROW, diff_line};
use crate::diff_tools::{ChangeMarks, Marks, full_rows};
use crate::icons;
use crate::ops::{Choice, choose, notify_ok, show_error};
use crate::state::{t, ta};

/// What "whole file" shows for the chosen file.
pub enum FileView {
    None,
    Loading,
    /// The working file, editable.
    Edit(Box<WholeEdit>),
    /// Read only (staged side, deleted file, or a file that cannot be
    /// edited): every line with the changes marked.
    Read {
        rows: Rc<Vec<DiffRow>>,
        /// Why it cannot be edited, if it could have been.
        note: Option<String>,
    },
    Message(String),
}

/// The working file open in the editor.
pub struct WholeEdit {
    pub path: String,
    pub file: TextFile,
    /// What the file is compared with (`\n` line endings).
    pub base: String,
    /// The text as last read or saved.
    pub saved: String,
    /// Created on the first render (it needs the window).
    pub editor: Option<Entity<EditorState>>,
    pub marks: Marks,
    pub dirty: bool,
}

/// One block of "changes only" being edited.
pub struct BlockEdit {
    pub hunk: usize,
    pub path: String,
    /// First line of the block in the working file (0-based).
    pub start: usize,
    /// The block's lines in the working file, as read.
    pub old: Vec<String>,
    /// The block before the changes (to mark what differs).
    pub base: String,
    pub editor: Option<Entity<EditorState>>,
    pub marks: Marks,
    pub dirty: bool,
}

/// Plain words for why a file cannot be edited.
pub fn edit_error_text(e: &EditError, cx: &App) -> String {
    match e {
        EditError::Binary => t(cx, "edit-binary"),
        EditError::NotUtf8 => t(cx, "edit-not-utf8"),
        EditError::TooLarge(n) => ta(
            cx,
            "edit-too-large",
            [("size", format!("{:.1}", *n as f64 / 1_048_576.0).into())],
        ),
        EditError::Missing => t(cx, "edit-missing"),
        EditError::Changed => t(cx, "edit-changed"),
        EditError::Io(e) => ta(cx, "edit-io", [("error", e.clone().into())]),
    }
}

fn normalize(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).replace("\r\n", "\n")
}

/// What the background read of "whole file" found.
enum Loaded {
    Edit {
        file: TextFile,
        base: String,
    },
    Read {
        diff: FileDiff,
        why: Option<EditError>,
    },
}

impl ChangesPanel {
    /// Whether the editor holds changes not written to disk.
    pub fn is_dirty(&self) -> bool {
        matches!(&self.file_view, FileView::Edit(e) if e.dirty)
            || self.block_edit.as_ref().is_some_and(|b| b.dirty)
    }

    /// The path with unsaved edits, if any.
    pub fn dirty_path(&self) -> Option<String> {
        match &self.file_view {
            FileView::Edit(e) if e.dirty => Some(e.path.clone()),
            _ => self
                .block_edit
                .as_ref()
                .filter(|b| b.dirty)
                .map(|b| b.path.clone()),
        }
    }

    /// Whether the chosen file can be edited at all (a working file that is
    /// not conflicted, nor deleted).
    pub(super) fn editable(&self, file: &FileChange, area: Area) -> bool {
        area == Area::Unstaged && !matches!(file.kind, ChangeKind::Deleted | ChangeKind::Conflicted)
    }

    /// Runs `then` now, or after asking what to do with unsaved edits.
    pub(super) fn guard(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let Some(path) = self.dirty_path() else {
            return then(self, window, cx);
        };
        let then = Rc::new(RefCell::new(Some(then)));
        let weak = cx.entity().downgrade();
        let (w1, t1) = (weak.clone(), then.clone());
        let discard = move |window: &mut Window, cx: &mut App| {
            let Some(then) = t1.borrow_mut().take() else {
                return;
            };
            w1.update(cx, |this, cx| {
                this.drop_edits(cx);
                then(this, window, cx)
            })
            .ok();
        };
        let save = move |window: &mut Window, cx: &mut App| {
            let Some(then) = then.borrow_mut().take() else {
                return;
            };
            weak.update(cx, |this, cx| {
                if this.save(window, cx) {
                    then(this, window, cx)
                }
            })
            .ok();
        };
        choose(
            window,
            ta(cx, "unsaved-title", [("file", path.into())]),
            t(cx, "unsaved-body"),
            vec![
                Choice::new(t(cx, "unsaved-discard"), false, discard),
                Choice::new(t(cx, "unsaved-save"), true, save),
            ],
            cx,
        );
    }

    /// Forgets unsaved edits.
    pub(super) fn drop_edits(&mut self, cx: &mut Context<Self>) {
        self.block_edit = None;
        if matches!(&self.file_view, FileView::Edit(e) if e.dirty) {
            self.file_view = FileView::None;
            self.load_whole(cx);
        }
        cx.notify();
    }

    /// Switches between "changes only" and "whole file".
    pub(super) fn set_whole(&mut self, whole: bool, window: &mut Window, cx: &mut Context<Self>) {
        if whole == self.whole {
            return;
        }
        self.guard(window, cx, move |this, _, cx| {
            this.whole = whole;
            this.block_edit = None;
            this.file_view = FileView::None;
            if whole {
                this.load_whole(cx);
            }
            cx.notify();
        });
    }

    /// Reads the chosen file for "whole file". An open editor with unsaved
    /// edits stays as it is; one without edits takes the file as it is now.
    pub(super) fn load_whole(&mut self, cx: &mut Context<Self>) {
        if !self.whole {
            return;
        }
        let (Some(file), Some(sel)) = (self.selected_file(), self.selected.clone()) else {
            self.file_view = FileView::None;
            return;
        };
        if let FileView::Edit(e) = &self.file_view
            && e.path == file.path
            && e.dirty
        {
            return;
        }
        let same_file = match &self.file_view {
            FileView::Edit(e) => e.path == file.path && sel.area == Area::Unstaged,
            _ => false,
        };
        if !same_file && !matches!(self.file_view, FileView::Read { .. }) {
            self.file_view = FileView::Loading;
        }
        self.whole_generation += 1;
        let generation = self.whole_generation;
        let editable = self.editable(&file, sel.area);
        let repo = self.repo.clone();
        let untracked = file.kind == ChangeKind::Untracked;
        let path = file.path.clone();
        cx.spawn(async move |this, cx| {
            let loaded = cx
                .background_executor()
                .spawn(async move {
                    let (base, new) = edit::sides(&repo, &path, sel.area, untracked);
                    if editable {
                        match edit::decode(&new) {
                            Ok(file) => {
                                return Loaded::Edit {
                                    file,
                                    base: normalize(&base),
                                };
                            }
                            Err(why) => {
                                return Loaded::Read {
                                    diff: rumbo_core::read::diff_bytes(&base, &new),
                                    why: Some(why),
                                };
                            }
                        }
                    }
                    Loaded::Read {
                        diff: rumbo_core::read::diff_bytes(&base, &new),
                        why: None,
                    }
                })
                .await;
            this.update(cx, |this, cx| {
                if this.whole_generation != generation {
                    return;
                }
                this.apply_whole(file.path.clone(), loaded, cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn apply_whole(&mut self, path: String, loaded: Loaded, cx: &mut Context<Self>) {
        match loaded {
            Loaded::Edit { file, base } => {
                if let FileView::Edit(e) = &mut self.file_view
                    && e.path == path
                {
                    if e.dirty {
                        return;
                    }
                    e.base = base;
                    if e.saved != file.text {
                        // Changed on disk: show the new text.
                        e.saved = file.text.clone();
                        e.editor = None;
                    }
                    e.file = file;
                    e.marks.update(&e.base, &e.saved);
                    return;
                }
                let marks: Marks = Rc::new(ChangeMarks::default());
                marks.update(&base, &file.text);
                self.file_view = FileView::Edit(Box::new(WholeEdit {
                    path,
                    saved: file.text.clone(),
                    file,
                    base,
                    editor: None,
                    marks,
                    dirty: false,
                }));
            }
            Loaded::Read { diff, why } => {
                let note = why.map(|e| edit_error_text(&e, cx));
                self.file_view = match diff {
                    FileDiff::Text(lines) => FileView::Read {
                        rows: Rc::new(full_rows(&lines)),
                        note,
                    },
                    FileDiff::Binary => FileView::Message(t(cx, "diff-binary")),
                    FileDiff::TooLarge(n) => FileView::Message(ta(
                        cx,
                        "diff-too-large",
                        [("size", format!("{:.1}", n as f64 / 1_048_576.0).into())],
                    )),
                };
            }
        }
    }

    /// Creates the editors that wait for a window.
    pub(super) fn ensure_editors(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let FileView::Edit(e) = &mut self.file_view
            && e.editor.is_none()
        {
            let (text, lang) = (e.saved.clone(), edit::language_of(&e.path));
            let marks = e.marks.clone();
            let editor = cx.new(|cx| {
                let mut state = EditorState::new(window, cx)
                    .language(lang)
                    .soft_wrap(false)
                    .default_value(text);
                state.create_line_decorations_collection(marks, cx);
                state
            });
            self.whole_sub = Some(
                cx.subscribe(&editor, |this, editor, event: &InputEvent, cx| {
                    if !matches!(event, InputEvent::Change) {
                        return;
                    }
                    let value = editor.read(cx).value().to_string();
                    if let FileView::Edit(e) = &mut this.file_view {
                        e.dirty = value != e.saved;
                        e.marks.update(&e.base, &value);
                        cx.notify();
                    }
                }),
            );
            e.editor = Some(editor);
        }
        if let Some(b) = &mut self.block_edit
            && b.editor.is_none()
        {
            let text = b.old.join("\n");
            let lang = edit::language_of(&b.path);
            let marks = b.marks.clone();
            let editor = cx.new(|cx| {
                let mut state = EditorState::new(window, cx)
                    .language(lang)
                    .soft_wrap(false)
                    .default_value(text);
                state.create_line_decorations_collection(marks, cx);
                state
            });
            // After the click that asked for it is fully handled.
            let focus = editor.clone();
            window.defer(cx, move |window, cx| {
                focus.update(cx, |s, cx| s.focus(window, cx));
            });
            self.block_sub = Some(
                cx.subscribe(&editor, |this, editor, event: &InputEvent, cx| {
                    if !matches!(event, InputEvent::Change) {
                        return;
                    }
                    let value = editor.read(cx).value().to_string();
                    if let Some(b) = &mut this.block_edit {
                        b.dirty = value != b.old.join("\n");
                        b.marks.update(&b.base, &value);
                        cx.notify();
                    }
                }),
            );
            b.editor = Some(editor);
        }
    }

    /// Starts editing block `hunk` of the chosen file ("changes only").
    pub(super) fn edit_block(&mut self, hunk: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.guard(window, cx, move |this, _, cx| {
            let (super::PatchState::Ready { patch, .. }, Some(file)) =
                (&this.patch, this.selected_file())
            else {
                return;
            };
            let Some(h) = patch.hunks().get(hunk) else {
                return;
            };
            let new_side: Vec<&rumbo_diff::Line> =
                h.lines.iter().filter(|l| l.kind != Kind::Removed).collect();
            let start = new_side
                .first()
                .and_then(|l| l.new)
                .map(|n| n - 1)
                .unwrap_or(0);
            let old: Vec<String> = new_side.iter().map(|l| l.text.clone()).collect();
            let marks: Marks = Rc::new(ChangeMarks::default());
            // Mark the block's own added lines.
            let base: Vec<String> = h
                .lines
                .iter()
                .filter(|l| l.kind != Kind::Added)
                .map(|l| l.text.clone())
                .collect();
            let base = base.join("\n");
            marks.update(&base, &old.join("\n"));
            this.block_edit = Some(BlockEdit {
                hunk,
                path: file.path.clone(),
                start,
                old,
                base,
                editor: None,
                marks,
                dirty: false,
            });
            this.hunk = Some(hunk);
            cx.notify();
        });
    }

    /// Mod+S and the Save buttons. Returns whether the file was written (or
    /// there was nothing to write).
    pub fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if let Some(b) = &self.block_edit {
            let Some(editor) = &b.editor else {
                return true;
            };
            let text = editor.read(cx).value().to_string();
            let path = b.path.clone();
            return match edit::save_block(&self.repo, &path, b.start, &b.old, &text) {
                Ok(()) => {
                    self.block_edit = None;
                    self.block_sub = None;
                    notify_ok(window, ta(cx, "edit-saved", [("file", path.into())]), cx);
                    self.load_patch(true, cx);
                    cx.emit(ChangesEvent::Changed { full: false });
                    cx.notify();
                    true
                }
                Err(e) => {
                    self.show_edit_error(&e, window, cx);
                    false
                }
            };
        }
        self.save_whole(false, window, cx)
    }

    /// Writes the whole file being edited. When it changed on disk
    /// meanwhile, asks which version stays, unless `overwrite` is set.
    fn save_whole(&mut self, overwrite: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let FileView::Edit(e) = &mut self.file_view else {
            return true;
        };
        let Some(editor) = &e.editor else {
            return true;
        };
        if !e.dirty {
            return true;
        }
        let text = editor.read(cx).value().to_string();
        let written = if overwrite {
            edit::write_file(&self.repo, &e.path, &e.file, &text)
        } else {
            edit::save_file(&self.repo, &e.path, &e.file, &e.saved, &text)
        };
        match written {
            Ok(()) => {
                e.saved = text;
                e.dirty = false;
                let path = e.path.clone();
                notify_ok(window, ta(cx, "edit-saved", [("file", path.into())]), cx);
                self.load_patch(true, cx);
                cx.emit(ChangesEvent::Changed { full: false });
                cx.notify();
                true
            }
            Err(EditError::Changed) => {
                let path = e.path.clone();
                self.ask_overwrite(path, window, cx);
                false
            }
            Err(err) => {
                self.show_edit_error(&err, window, cx);
                false
            }
        }
    }

    /// The file changed on disk since the editor read it: keep the
    /// editor's text or the disk's.
    fn ask_overwrite(&mut self, path: String, window: &mut Window, cx: &mut Context<Self>) {
        let weak = cx.entity().downgrade();
        let reload = {
            let weak = weak.clone();
            move |_: &mut Window, cx: &mut App| {
                weak.update(cx, |this, cx| this.drop_edits(cx)).ok();
            }
        };
        let overwrite = move |window: &mut Window, cx: &mut App| {
            weak.update(cx, |this, cx| this.save_whole(true, window, cx))
                .ok();
        };
        choose(
            window,
            ta(cx, "edit-conflict-title", [("file", path.into())]),
            t(cx, "edit-conflict-body"),
            vec![
                Choice::new(t(cx, "edit-conflict-reload"), false, reload),
                Choice::new(t(cx, "edit-conflict-overwrite"), true, overwrite),
            ],
            cx,
        );
    }

    fn show_edit_error(&self, e: &EditError, window: &mut Window, cx: &mut Context<Self>) {
        let text = edit_error_text(e, cx);
        show_error(
            window,
            t(cx, "edit-save-failed"),
            &rumbo_core::Error::Read(text),
            cx,
        );
    }

    /// The Save button and the "unsaved" mark of the diff header.
    pub(super) fn save_controls(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let editing = matches!(self.file_view, FileView::Edit(_)) && self.whole;
        if !editing && self.block_edit.is_none() {
            return None;
        }
        let dirty = self.is_dirty();
        let warning = cx.theme().warning;
        Some(
            h_flex()
                .flex_none()
                .gap_1p5()
                .when(dirty, |d| {
                    d.child(div().size(px(7.0)).rounded_full().bg(warning))
                        .when(self.big, |d| {
                            d.child(div().text_color(warning).child(t(cx, "edit-unsaved")))
                        })
                })
                .child(
                    Button::new("save-file")
                        .xsmall()
                        .when(dirty, |b| b.primary())
                        .when(!dirty, |b| b.ghost())
                        .icon(Icon::new(icons::SAVE))
                        .when(dirty || self.big, |b| b.label(t(cx, "edit-save")))
                        .tooltip(ta(
                            cx,
                            "edit-save-tip",
                            [("keys", super::shortcut_text(crate::actions::m!("s")).into())],
                        ))
                        .disabled(!dirty)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.save(window, cx);
                        })),
                )
                .into_any_element(),
        )
    }

    /// The diff area in "whole file" mode.
    pub(super) fn render_whole(&self, header: AnyElement, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let (muted_fg, warning) = (theme.muted_foreground, theme.warning);
        let message = |text: String| {
            div()
                .p_4()
                .text_sm()
                .text_color(muted_fg)
                .child(text)
                .into_any_element()
        };
        let body = match &self.file_view {
            FileView::None | FileView::Loading => crate::skeletons::lines(10),
            FileView::Message(m) => message(m.clone()),
            FileView::Edit(e) => match &e.editor {
                Some(editor) => div()
                    .flex_1()
                    .min_h_0()
                    .border_t_1()
                    .border_color(theme.border)
                    .child(
                        Editor::new(editor)
                            .bordered(false)
                            .h(relative(1.0))
                            .xsmall(),
                    )
                    .into_any_element(),
                None => crate::skeletons::lines(10),
            },
            FileView::Read { rows, note } => {
                let rows = rows.clone();
                let scroll = self.whole_scroll.clone();
                let list = uniform_list("whole-diff", rows.len(), move |range, _, cx| {
                    let theme = cx.theme();
                    let (muted_fg, muted) = (theme.muted_foreground, theme.muted);
                    range
                        .map(|i| match &rows[i] {
                            DiffRow::Skipped(n) => h_flex()
                                .h(px(DIFF_ROW))
                                .px_3()
                                .bg(muted.opacity(0.5))
                                .text_color(muted_fg)
                                .child(crate::state::ta(
                                    cx,
                                    "diff-skipped",
                                    [("count", (*n).into())],
                                ))
                                .into_any_element(),
                            DiffRow::Line(line) => diff_line(line, cx).into_any_element(),
                        })
                        .collect()
                })
                .track_scroll(&scroll)
                .size_full()
                .font_family(theme.mono_font_family.clone())
                .text_xs();
                v_flex()
                    .flex_1()
                    .min_h_0()
                    .when_some(note.clone(), |d, note| {
                        d.child(
                            h_flex()
                                .flex_none()
                                .px_3()
                                .py_1()
                                .gap_2()
                                .text_xs()
                                .text_color(warning)
                                .child(Icon::new(icons::EDIT).size(px(12.0)))
                                .child(note),
                        )
                    })
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .min_h_0()
                            .child(list)
                            .vertical_scrollbar(&scroll),
                    )
                    .into_any_element()
            }
        };
        v_flex()
            .size_full()
            .child(header)
            .child(body)
            .into_any_element()
    }

    /// The block being edited ("changes only"): the editor and its buttons.
    pub(super) fn render_block_edit(
        &self,
        header: AnyElement,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(b) = self.block_edit.as_ref() else {
            return header;
        };
        let theme = cx.theme();
        let (muted_fg, border, muted) = (theme.muted_foreground, theme.border, theme.muted);
        let lines = b.old.len().max(1);
        let title = ta(
            cx,
            "edit-block-title",
            [
                ("number", (b.hunk + 1).into()),
                ("from", (b.start + 1).into()),
                ("to", (b.start + lines).into()),
            ],
        );
        let editor = b.editor.clone();
        {
            v_flex()
                .size_full()
                .child(header)
                .child(
                    h_flex()
                        .flex_none()
                        .px_3()
                        .py_1()
                        .gap_2()
                        .bg(muted.opacity(0.6))
                        .border_t_1()
                        .border_color(border)
                        .text_xs()
                        .child(Icon::new(icons::EDIT).size(px(12.0)).text_color(muted_fg))
                        .child(div().flex_1().text_color(muted_fg).child(title))
                        .child(
                            Button::new("block-cancel")
                                .ghost()
                                .xsmall()
                                .label(t(cx, "edit-cancel"))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.block_edit = None;
                                    this.block_sub = None;
                                    cx.notify();
                                })),
                        ),
                )
                .child(div().flex_1().min_h_0().children(editor.map(|editor| {
                    Editor::new(&editor)
                        .bordered(false)
                        .h(relative(1.0))
                        .xsmall()
                })))
                .child(
                    div()
                        .flex_none()
                        .px_3()
                        .py_1()
                        .border_t_1()
                        .border_color(border)
                        .text_xs()
                        .text_color(muted_fg)
                        .child(t(cx, "edit-block-hint")),
                )
                .into_any_element()
        }
    }

    /// Whether the chosen file's blocks can be edited ("changes only").
    pub(super) fn blocks_editable(&self) -> bool {
        match (self.selected.as_ref(), self.selected_file()) {
            (Some(Selected { area, .. }), Some(file)) => self.editable(&file, *area),
            _ => false,
        }
    }
}
