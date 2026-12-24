//! Right panel for a commit: its message, author and files; the diffs show
//! only when it is large. The
//! uncommitted changes have their own panel (`changes`).

use std::path::PathBuf;
use std::rc::Rc;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::{ContextMenuExt as _, PopupMenuItem};
use gpui_kit::component::{ActiveTheme as _, IconName, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use rumbo_core::{CommitDetail, FileChange, FileDiff};
use rumbo_diff::{Kind, RichLine, Row as DiffRow};

use crate::diff_tools::{
    expand_button, file_button, full_rows, mode_toggle, open_large, panel_tools,
};
use crate::smooth::SmoothScroll as _;
use crate::state::{i18n, t, ta};
use crate::theme::{change_color, change_label, change_letter, diff_bg};

/// Unchanged lines kept around each change.
const CONTEXT: usize = 3;
pub const DIFF_ROW: f32 = 20.0;

/// What the panel shows.
#[derive(Clone)]
pub enum Content {
    Loading,
    Commit(Rc<CommitDetail>),
    Failed(String),
}

enum DiffState {
    None,
    Loading,
    Text {
        rows: Rc<Vec<DiffRow>>,
        /// Every line of the file.
        full: Rc<Vec<DiffRow>>,
        added: usize,
        removed: usize,
    },
    Binary,
    TooLarge(usize),
    Failed(String),
}

/// Emitted for the repository view.
pub enum DetailEvent {
    /// The close button was pressed.
    Close,
    /// Show the history of this file.
    History(String),
}

pub struct DetailPanel {
    repo: PathBuf,
    content: Content,
    file: Option<usize>,
    diff: DiffState,
    diff_scroll: UniformListScrollHandle,
    files_scroll: ScrollHandle,
    /// Increases with every request, so late answers are dropped.
    generation: u64,
    /// The commit shown is a stash (new files live in a third parent).
    stash: bool,
    /// Show the whole file, not only the changes.
    whole: bool,
    /// The diff takes the whole repository view.
    big: bool,
    focus: FocusHandle,
}

impl EventEmitter<DetailEvent> for DetailPanel {}

impl DetailPanel {
    pub fn new(repo: PathBuf, cx: &mut Context<Self>) -> Self {
        Self {
            repo,
            content: Content::Loading,
            file: None,
            diff: DiffState::None,
            diff_scroll: UniformListScrollHandle::new(),
            files_scroll: ScrollHandle::new(),
            generation: 0,
            stash: false,
            whole: false,
            big: false,
            focus: cx.focus_handle(),
        }
    }

    /// Shows the diff large (side by side with the file list) or not.
    pub fn set_big(&mut self, big: bool, cx: &mut Context<Self>) {
        self.big = big;
        cx.notify();
    }

    /// Id of the commit shown, if any.
    pub fn commit_id(&self) -> Option<&str> {
        match &self.content {
            Content::Commit(d) => Some(&d.id),
            _ => None,
        }
    }

    pub fn show_commit(&mut self, id: String, cx: &mut Context<Self>) {
        self.show(id, false, cx);
    }

    /// Shows what a stash saved.
    pub fn show_stash(&mut self, id: String, cx: &mut Context<Self>) {
        self.show(id, true, cx);
    }

    fn show(&mut self, id: String, stash: bool, cx: &mut Context<Self>) {
        if self.commit_id() == Some(id.as_str()) && self.stash == stash {
            return;
        }
        self.stash = stash;
        self.generation += 1;
        let generation = self.generation;
        self.content = Content::Loading;
        self.file = None;
        self.diff = DiffState::None;
        let repo = self.repo.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    if stash {
                        rumbo_core::stash::detail(&repo, &id)
                    } else {
                        rumbo_core::read::commit_detail(&repo, &id)
                    }
                })
                .await;
            this.update(cx, |this, cx| {
                if this.generation != generation {
                    return;
                }
                match result {
                    Ok(detail) => {
                        let first = (!detail.files.is_empty()).then_some(0);
                        this.content = Content::Commit(Rc::new(detail));
                        if let Some(first) = first {
                            this.select_file(first, cx);
                        }
                    }
                    Err(e) => this.content = Content::Failed(e.to_string()),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn set_whole(&mut self, whole: bool, cx: &mut Context<Self>) {
        self.whole = whole;
        self.diff_scroll.scroll_to_item(0, ScrollStrategy::Top);
        cx.notify();
    }

    fn files(&self) -> Option<&[FileChange]> {
        match &self.content {
            Content::Commit(d) => Some(&d.files),
            _ => None,
        }
    }

    pub fn select_file(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(file) = self.files().and_then(|f| f.get(index)).cloned() else {
            return;
        };
        self.generation += 1;
        let generation = self.generation;
        self.file = Some(index);
        self.diff = DiffState::Loading;
        self.diff_scroll.scroll_to_item(0, ScrollStrategy::Top);
        let repo = self.repo.clone();
        let Some(commit) = self.commit_id().map(str::to_string) else {
            return;
        };
        let stash = self.stash;
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    if stash {
                        rumbo_core::stash::file_diff(&repo, &commit, &file)
                    } else {
                        rumbo_core::read::commit_file_diff(&repo, &commit, &file)
                    }
                })
                .await;
            this.update(cx, |this, cx| {
                if this.generation != generation {
                    return;
                }
                this.diff = match result {
                    Ok(FileDiff::Text(lines)) => {
                        let (added, removed) = rumbo_diff::stats(&lines);
                        DiffState::Text {
                            full: Rc::new(full_rows(&lines)),
                            rows: Rc::new(rumbo_diff::with_context(lines, CONTEXT)),
                            added,
                            removed,
                        }
                    }
                    Ok(FileDiff::Binary) => DiffState::Binary,
                    Ok(FileDiff::TooLarge(n)) => DiffState::TooLarge(n),
                    Err(e) => DiffState::Failed(e.to_string()),
                };
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn render_header(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let title = match &self.content {
            Content::Commit(d) => d.message.lines().next().unwrap_or_default().to_string(),
            Content::Loading => String::new(),
            Content::Failed(_) => String::new(),
        };
        h_flex()
            .flex_none()
            .items_start()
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
                    .text_color(theme.foreground)
                    .child(title),
            )
            .child(
                Button::new("close-panel")
                    .ghost()
                    .xsmall()
                    .icon(IconName::Close)
                    .tooltip(t(cx, "close-panel"))
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(DetailEvent::Close))),
            )
    }

    fn render_meta(
        &self,
        detail: &CommitDetail,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let strings = i18n(cx);
        let body: String = detail
            .message
            .lines()
            .skip(1)
            .collect::<Vec<_>>()
            .join("\n")
            .trim()
            .to_string();
        let label = |text: String| {
            div()
                .w(px(64.0))
                .flex_none()
                .text_color(theme.muted_foreground)
                .child(text)
        };
        let short = |id: &str| id[..id.len().min(10)].to_string();
        let mono = theme.mono_font_family.clone();
        v_flex()
            .flex_none()
            .px_4()
            .pb_3()
            .gap_1()
            .text_xs()
            .when(!body.is_empty(), |d| {
                d.child(
                    div()
                        .pb_2()
                        .text_sm()
                        .text_color(theme.muted_foreground)
                        .max_h(px(120.0))
                        .overflow_hidden()
                        .child(body),
                )
            })
            .child(
                h_flex()
                    .child(label(t(cx, "detail-author")))
                    .child(format!("{} <{}>", detail.author, detail.email)),
            )
            .child(h_flex().child(label(t(cx, "detail-date"))).child(format!(
                "{} · {}",
                strings.date(detail.time, detail.offset_minutes),
                strings.ago(detail.time)
            )))
            .child(
                h_flex()
                    .child(label(t(cx, "detail-commit")))
                    .child(div().font_family(mono.clone()).child(short(&detail.id))),
            )
            .when(!detail.parents.is_empty(), |d| {
                d.child(
                    h_flex().child(label(t(cx, "detail-parents"))).child(
                        div().font_family(mono.clone()).child(
                            detail
                                .parents
                                .iter()
                                .map(|p| short(p))
                                .collect::<Vec<_>>()
                                .join("  "),
                        ),
                    ),
                )
            })
    }

    fn render_files(
        &self,
        files: &[FileChange],
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let dark = theme.is_dark();
        let (hover, active, muted_fg, border) = (
            theme.list_hover,
            theme.list_active,
            theme.muted_foreground,
            theme.border,
        );
        let rows: Vec<_> = files
            .iter()
            .enumerate()
            .map(|(i, f)| {
                let color = change_color(f.kind, dark);
                let selected = self.file == Some(i);
                let (dir, name) = match f.path.rsplit_once('/') {
                    Some((d, n)) => (format!("{d}/"), n.to_string()),
                    None => (String::new(), f.path.clone()),
                };
                let (weak, path) = (cx.entity().downgrade(), f.path.clone());
                h_flex()
                    .id(("file", i))
                    .px_4()
                    .h(px(26.0))
                    .gap_2()
                    .text_sm()
                    .cursor_pointer()
                    .when(selected, |d| d.bg(active))
                    .when(!selected, |d| d.hover(move |s| s.bg(hover)))
                    .on_click(cx.listener(move |this, _, _, cx| this.select_file(i, cx)))
                    .context_menu(move |menu, _, cx| {
                        let (weak, path) = (weak.clone(), path.clone());
                        menu.item(PopupMenuItem::new(t(cx, "file-history")).on_click(
                            move |_, _, cx| {
                                let path = path.clone();
                                weak.update(cx, |_, cx| cx.emit(DetailEvent::History(path)))
                                    .ok();
                            },
                        ))
                    })
                    .child(
                        div()
                            .flex_none()
                            .w(px(16.0))
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .text_color(color)
                            .child(change_letter(f.kind)),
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
                            .child(t(cx, change_label(f.kind))),
                    )
                    .when(!self.big, |d| {
                        let entity = cx.entity();
                        d.child(file_button(i, cx, move |window, cx| {
                            let focus = entity.update(cx, |this, cx| {
                                this.select_file(i, cx);
                                this.focus.clone()
                            });
                            open_large(&focus, window, cx);
                        }))
                    })
            })
            .collect();
        v_flex()
            .flex_1()
            .min_h_0()
            .border_t_1()
            .border_color(border)
            .child(
                h_flex()
                    .flex_none()
                    .pl_4()
                    .pr_3()
                    .pt_2()
                    .pb_1()
                    .child(
                        div()
                            .flex_1()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(muted_fg)
                            .child(format!("{} · {}", t(cx, "detail-files"), files.len())),
                    )
                    .when(!self.big && self.file.is_some(), |d| {
                        d.child(panel_tools(
                            self.whole,
                            &self.focus,
                            cx,
                            cx.listener(|this, whole: &bool, _, cx| this.set_whole(*whole, cx)),
                        ))
                    }),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(
                        v_flex()
                            .id("files")
                            .size_full()
                            .overflow_y_scroll()
                            .track_scroll(&self.files_scroll)
                            .pb_1()
                            .children(rows),
                    )
                    .smooth_scrollbar(&self.files_scroll),
            )
    }

    fn render_diff(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let muted_fg = theme.muted_foreground;
        let message = |text: String| {
            div()
                .p_4()
                .text_sm()
                .text_color(muted_fg)
                .child(text)
                .into_any_element()
        };
        let file = self
            .file
            .and_then(|i| self.files().and_then(|f| f.get(i)))
            .cloned();
        match &self.diff {
            DiffState::None => message(t(cx, "pick-file")),
            DiffState::Loading => crate::skeletons::lines(10),
            DiffState::Binary => message(t(cx, "diff-binary")),
            DiffState::TooLarge(n) => message(ta(
                cx,
                "diff-too-large",
                [("size", format!("{:.1}", *n as f64 / 1_048_576.0).into())],
            )),
            DiffState::Failed(e) => message(e.clone()),
            DiffState::Text {
                rows,
                full,
                added,
                removed,
            } => {
                let rows = if self.whole {
                    full.clone()
                } else {
                    rows.clone()
                };
                let count = rows.len();
                let dark = theme.is_dark();
                let mono = theme.mono_font_family.clone();
                let header = h_flex()
                    .flex_none()
                    .px_4()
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
                            .text_color(crate::theme::change_color(
                                rumbo_core::ChangeKind::Added,
                                dark,
                            ))
                            .child(format!("+{added}")),
                    )
                    .child(
                        div()
                            .text_color(crate::theme::change_color(
                                rumbo_core::ChangeKind::Deleted,
                                dark,
                            ))
                            .child(format!("−{removed}")),
                    )
                    .child(mode_toggle(
                        "detail-mode",
                        self.whole,
                        self.big,
                        cx,
                        cx.listener(|this, whole: &bool, _, cx| this.set_whole(*whole, cx)),
                    ))
                    .child(expand_button(
                        "detail-expand",
                        self.big,
                        self.focus.clone(),
                        cx,
                    ));
                if count == 0 || (*added == 0 && *removed == 0) {
                    return v_flex()
                        .size_full()
                        .child(header)
                        .child(message(t(cx, "diff-same")))
                        .into_any_element();
                }
                let scroll = self.diff_scroll.clone();
                let list = uniform_list("diff", count, move |range, _, cx| {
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
        }
    }
}

/// One line of a diff: line numbers, a sign and the text, with the changed
/// words highlighted.
pub fn diff_line(line: &RichLine, cx: &App) -> Div {
    let theme = cx.theme();
    let dark = theme.is_dark();
    let (muted_fg, fg) = (theme.muted_foreground, theme.foreground);
    let (sign, bg) = match line.kind {
        Kind::Added => ("+", Some(diff_bg(true, dark, false))),
        Kind::Removed => ("−", Some(diff_bg(false, dark, false))),
        Kind::Same => (" ", None),
    };
    let number = |n: Option<usize>| {
        div()
            .flex_none()
            .w(px(38.0))
            .pr_2()
            .text_right()
            .text_color(muted_fg.opacity(0.7))
            .child(n.map(|n| n.to_string()).unwrap_or_default())
    };
    let pieces = line.spans.iter().map(|s| {
        let strong = line.spans.len() > 1 && s.kind != Kind::Same;
        div()
            .flex_none()
            .when(strong, |d| {
                d.bg(diff_bg(s.kind == Kind::Added, dark, true))
                    .rounded_sm()
            })
            .child(s.text.replace('\t', "    "))
    });
    h_flex()
        .h(px(DIFF_ROW))
        .w_full()
        .when_some(bg, |d, bg| d.bg(bg))
        .child(number(line.old))
        .child(number(line.new))
        .child(
            div()
                .flex_none()
                .w(px(14.0))
                .text_color(muted_fg)
                .child(sign),
        )
        .child(
            h_flex()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_color(fg)
                .children(pieces),
        )
}

impl Render for DetailPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let (bg, danger) = (theme.background, theme.danger);
        let border = theme.border;
        let mut panel = v_flex()
            .size_full()
            .bg(crate::glass::surface(bg, cx))
            .track_focus(&self.focus)
            .child(self.render_header(cx));
        match self.content.clone() {
            Content::Loading => panel = panel.child(crate::skeletons::lines(6)),
            Content::Failed(e) => {
                panel = panel.child(div().px_4().text_sm().text_color(danger).child(e));
            }
            Content::Commit(detail) if self.big => {
                // Large: commit and files on the left, the diff on the right.
                return h_flex()
                    .size_full()
                    .bg(crate::glass::surface(bg, cx))
                    .track_focus(&self.focus)
                    .child(
                        v_flex()
                            .flex_none()
                            .w(px(380.0))
                            .h_full()
                            .border_r_1()
                            .border_color(border)
                            .child(self.render_header(cx))
                            .child(self.render_meta(&detail, cx))
                            .child(self.render_files(&detail.files, cx)),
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
            Content::Commit(detail) => {
                panel = panel
                    .child(self.render_meta(&detail, cx))
                    .child(self.render_files(&detail.files, cx));
            }
        }
        panel.into_any_element()
    }
}
