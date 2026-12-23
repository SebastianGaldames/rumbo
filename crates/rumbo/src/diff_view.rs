//! A file diff loaded in the background, for the panels that compare
//! branches and show a file's history.

use std::rc::Rc;

use gpui_kit::component::{ActiveTheme as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use rumbo_core::{ChangeKind, Error, FileChange, FileDiff};
use rumbo_diff::Row as DiffRow;

use crate::detail::{DIFF_ROW, diff_line};
use crate::diff_tools::{expand_button, full_rows, mode_toggle};
use crate::smooth::SmoothScroll as _;
use crate::state::{t, ta};
use crate::theme::change_color;

/// Unchanged lines kept around each change.
const CONTEXT: usize = 3;

enum State {
    None,
    Loading,
    Text {
        rows: Rc<Vec<DiffRow>>,
        full: Rc<Vec<DiffRow>>,
        added: usize,
        removed: usize,
    },
    Binary,
    TooLarge(usize),
    Failed(String),
}

pub struct DiffView {
    file: Option<FileChange>,
    /// A short note next to the path (the commit, for example).
    note: Option<String>,
    state: State,
    scroll: UniformListScrollHandle,
    generation: u64,
    /// Show the whole file, not only the changes.
    whole: bool,
    /// Inside the repository view: the enlarge button starts from here.
    focus: FocusHandle,
    big: bool,
}

impl DiffView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            file: None,
            note: None,
            state: State::None,
            scroll: UniformListScrollHandle::new(),
            generation: 0,
            whole: false,
            focus: cx.focus_handle(),
            big: false,
        }
    }

    /// Whether the diff is shown large (only changes the button).
    pub fn set_big(&mut self, big: bool, cx: &mut Context<Self>) {
        self.big = big;
        cx.notify();
    }

    pub fn whole(&self) -> bool {
        self.whole
    }

    pub fn set_whole(&mut self, whole: bool, cx: &mut Context<Self>) {
        self.whole = whole;
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        cx.notify();
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.generation += 1;
        self.file = None;
        self.note = None;
        self.state = State::None;
        cx.notify();
    }

    /// Shows the diff `work` reads in the background.
    pub fn load(
        &mut self,
        file: FileChange,
        note: Option<String>,
        work: impl FnOnce() -> Result<FileDiff, Error> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        self.generation += 1;
        let generation = self.generation;
        self.file = Some(file);
        self.note = note;
        self.state = State::Loading;
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        cx.spawn(async move |this, cx| {
            let result = cx.background_executor().spawn(async move { work() }).await;
            this.update(cx, |this, cx| {
                if this.generation != generation {
                    return;
                }
                this.state = match result {
                    Ok(FileDiff::Text(lines)) => {
                        let (added, removed) = rumbo_diff::stats(&lines);
                        State::Text {
                            full: Rc::new(full_rows(&lines)),
                            rows: Rc::new(rumbo_diff::with_context(lines, CONTEXT)),
                            added,
                            removed,
                        }
                    }
                    Ok(FileDiff::Binary) => State::Binary,
                    Ok(FileDiff::TooLarge(n)) => State::TooLarge(n),
                    Err(e) => State::Failed(e.to_string()),
                };
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }
}

impl Render for DiffView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let (muted_fg, border) = (theme.muted_foreground, theme.border);
        let dark = theme.is_dark();
        let mono = theme.mono_font_family.clone();
        let message = |text: String| div().p_4().text_sm().text_color(muted_fg).child(text);
        let Some(file) = self.file.clone() else {
            return v_flex()
                .size_full()
                .child(message(t(cx, "pick-file")))
                .into_any_element();
        };
        let (added, removed) = match &self.state {
            State::Text { added, removed, .. } => (*added, *removed),
            _ => (0, 0),
        };
        let header = h_flex()
            .flex_none()
            .px_4()
            .py_1p5()
            .gap_2()
            .text_xs()
            .border_t_1()
            .border_color(border)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::MEDIUM)
                    .child(file.path.clone()),
            )
            .when_some(file.old_path.clone(), |d, old| {
                d.child(div().text_color(muted_fg).truncate().child(ta(
                    cx,
                    "renamed-from",
                    [("path", old.into())],
                )))
            })
            .when_some(self.note.clone(), |d, note| {
                d.child(div().flex_none().text_color(muted_fg).child(note))
            })
            .when(matches!(self.state, State::Text { .. }), |d| {
                d.child(
                    div()
                        .text_color(change_color(ChangeKind::Added, dark))
                        .child(format!("+{added}")),
                )
                .child(
                    div()
                        .text_color(change_color(ChangeKind::Deleted, dark))
                        .child(format!("−{removed}")),
                )
                .child(mode_toggle(
                    "view-mode",
                    self.whole,
                    self.big,
                    cx,
                    cx.listener(|this, whole: &bool, _, cx| this.set_whole(*whole, cx)),
                ))
            })
            .child(expand_button(
                "view-expand",
                self.big,
                self.focus.clone(),
                cx,
            ));
        let body = match &self.state {
            State::None => message(t(cx, "pick-file")).into_any_element(),
            State::Loading => crate::skeletons::lines(14),
            State::Binary => message(t(cx, "diff-binary")).into_any_element(),
            State::TooLarge(n) => message(ta(
                cx,
                "diff-too-large",
                [("size", format!("{:.1}", *n as f64 / 1_048_576.0).into())],
            ))
            .into_any_element(),
            State::Failed(e) => message(e.clone()).into_any_element(),
            State::Text { rows, .. } if rows.is_empty() || (added == 0 && removed == 0) => {
                message(t(cx, "diff-same")).into_any_element()
            }
            State::Text { rows, full, .. } => {
                let rows = if self.whole {
                    full.clone()
                } else {
                    rows.clone()
                };
                let scroll = self.scroll.clone();
                let list = uniform_list("diff-view", rows.len(), move |range, _, cx| {
                    let theme = cx.theme();
                    let (muted_fg, muted) = (theme.muted_foreground, theme.muted);
                    range
                        .map(|i| match &rows[i] {
                            DiffRow::Skipped(n) => h_flex()
                                .h(px(DIFF_ROW))
                                .px_3()
                                .bg(muted.opacity(0.5))
                                .text_color(muted_fg)
                                .child(ta(cx, "diff-skipped", [("count", (*n).into())]))
                                .into_any_element(),
                            DiffRow::Line(line) => diff_line(line, cx).into_any_element(),
                        })
                        .collect()
                })
                .track_scroll(&scroll)
                .size_full()
                .font_family(mono)
                .text_xs();
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(list)
                    .smooth_scrollbar(&scroll)
                    .into_any_element()
            }
        };
        v_flex()
            .size_full()
            .track_focus(&self.focus)
            .child(header)
            .child(body)
            .into_any_element()
    }
}
