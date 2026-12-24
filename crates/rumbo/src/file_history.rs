//! Right panel with the history of one file: the commits that changed it
//! (following renames) and, for the chosen one, what changed in the file.

use std::path::PathBuf;
use std::rc::Rc;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme as _, IconName, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use rumbo_core::history::FileCommit;

use crate::diff_tools::{file_button, open_large, panel_tools};
use crate::diff_view::DiffView;
use crate::smooth::SmoothScroll as _;
use crate::state::{i18n, t, ta};

pub enum HistoryEvent {
    Close,
    /// Show this commit in the graph.
    Reveal(String),
}

enum State {
    Loading,
    Ready(Rc<Vec<FileCommit>>),
    Failed(String),
}

pub struct HistoryPanel {
    repo: PathBuf,
    path: String,
    state: State,
    selected: Option<usize>,
    diff: Entity<DiffView>,
    /// The diff takes the whole repository view.
    big: bool,
    /// Enlarging starts from here, since the diff is not on screen.
    focus: FocusHandle,
    scroll: ScrollHandle,
    generation: u64,
}

impl EventEmitter<HistoryEvent> for HistoryPanel {}

impl HistoryPanel {
    /// The diff shows only while large.
    pub fn set_big(&mut self, big: bool, cx: &mut Context<Self>) {
        self.big = big;
        cx.notify();
        self.diff.update(cx, |d, cx| d.set_big(big, cx));
    }

    pub fn new(repo: PathBuf, cx: &mut Context<Self>) -> Self {
        Self {
            repo,
            path: String::new(),
            state: State::Loading,
            selected: None,
            diff: cx.new(DiffView::new),
            big: false,
            focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            generation: 0,
        }
    }

    pub fn show(&mut self, path: String, cx: &mut Context<Self>) {
        self.generation += 1;
        let generation = self.generation;
        self.path = path.clone();
        self.state = State::Loading;
        self.selected = None;
        self.diff.update(cx, |d, cx| d.clear(cx));
        let repo = self.repo.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { rumbo_core::history::file_history(&repo, &path) })
                .await;
            this.update(cx, |this, cx| {
                if this.generation != generation {
                    return;
                }
                match result {
                    Ok(list) => {
                        let any = !list.is_empty();
                        this.state = State::Ready(Rc::new(list));
                        if any {
                            this.select(0, cx);
                        }
                    }
                    Err(e) => this.state = State::Failed(e.to_string()),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn select(&mut self, index: usize, cx: &mut Context<Self>) {
        let State::Ready(list) = &self.state else {
            return;
        };
        let Some(entry) = list.get(index).cloned() else {
            return;
        };
        self.selected = Some(index);
        let repo = self.repo.clone();
        let note = entry.commit.short_id().to_string();
        let file = entry.file.clone();
        self.diff.update(cx, |d, cx| {
            d.load(
                entry.file.clone(),
                Some(note),
                move || rumbo_core::read::commit_file_diff(&repo, &entry.commit.id, &file),
                cx,
            )
        });
        cx.notify();
    }
}

impl Render for HistoryPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let (bg, fg, muted_fg, hover, active, danger, border) = (
            theme.background,
            theme.foreground,
            theme.muted_foreground,
            theme.list_hover,
            theme.list_active,
            theme.danger,
            theme.border,
        );
        let name = self.path.rsplit('/').next().unwrap_or_default().to_string();
        let header = h_flex()
            .flex_none()
            .items_start()
            .gap_2()
            .px_4()
            .pt_3()
            .pb_2()
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_base()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(fg)
                            .truncate()
                            .child(ta(cx, "history-title", [("name", name.into())])),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(muted_fg)
                            .truncate()
                            .child(self.path.clone()),
                    ),
            )
            .child(
                Button::new("close-history")
                    .ghost()
                    .xsmall()
                    .icon(IconName::Close)
                    .tooltip(t(cx, "close-panel"))
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(HistoryEvent::Close))),
            );
        let list: AnyElement = match &self.state {
            State::Loading => crate::skeletons::list(6),
            State::Failed(e) => div()
                .px_4()
                .text_sm()
                .text_color(danger)
                .child(e.clone())
                .into_any_element(),
            State::Ready(list) if list.is_empty() => div()
                .px_4()
                .text_sm()
                .text_color(muted_fg)
                .child(t(cx, "history-empty"))
                .into_any_element(),
            State::Ready(list) => {
                let strings = i18n(cx);
                let rows: Vec<_> = list
                    .iter()
                    .enumerate()
                    .map(|(i, entry)| {
                        let selected = self.selected == Some(i);
                        let id = entry.commit.id.clone();
                        let renamed = entry.file.old_path.clone();
                        let text = v_flex().flex_1().min_w_0().gap_0p5();
                        h_flex()
                            .id(("history-row", i))
                            .px_4()
                            .py_1()
                            .gap_2()
                            .cursor_pointer()
                            .when(selected, |d| d.bg(active))
                            .when(!selected, |d| d.hover(move |s| s.bg(hover)))
                            .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                                if event.click_count() >= 2 {
                                    cx.emit(HistoryEvent::Reveal(id.clone()));
                                } else {
                                    this.select(i, cx);
                                }
                            }))
                            .child(
                                text.child(
                                    div()
                                        .text_sm()
                                        .truncate()
                                        .child(entry.commit.subject.clone()),
                                )
                                .child(
                                    h_flex()
                                        .gap_2()
                                        .text_xs()
                                        .text_color(muted_fg)
                                        .child(div().truncate().child(entry.commit.author.clone()))
                                        .child(
                                            div().flex_none().child(strings.ago(entry.commit.time)),
                                        )
                                        .child(
                                            div()
                                                .flex_none()
                                                .font_family(cx.theme().mono_font_family.clone())
                                                .child(entry.commit.short_id().to_string()),
                                        )
                                        .when_some(renamed, |d, old| {
                                            d.child(div().truncate().child(ta(
                                                cx,
                                                "renamed-from",
                                                [("path", old.into())],
                                            )))
                                        }),
                                ),
                            )
                            .when(!self.big, |d| {
                                let entity = cx.entity();
                                d.child(file_button(i, cx, move |window, cx| {
                                    let focus = entity.update(cx, |this, cx| {
                                        this.select(i, cx);
                                        this.focus.clone()
                                    });
                                    open_large(&focus, window, cx);
                                }))
                            })
                    })
                    .collect();
                div()
                    .relative()
                    .when(self.big, |d| d.max_h(px(280.0)))
                    .when(!self.big, |d| d.size_full())
                    .child(
                        v_flex()
                            .id("history-list")
                            .when(self.big, |d| d.max_h(px(280.0)))
                            .when(!self.big, |d| d.size_full())
                            .overflow_y_scroll()
                            .track_scroll(&self.scroll)
                            .pb_1()
                            .children(rows),
                    )
                    .smooth_scrollbar(&self.scroll)
                    .into_any_element()
            }
        };
        let count = match &self.state {
            State::Ready(l) => Some(l.len()),
            _ => None,
        };
        v_flex()
            .size_full()
            .bg(crate::glass::surface(bg, cx))
            .track_focus(&self.focus)
            .child(header)
            .when_some(count, |d, n| {
                d.child(
                    h_flex()
                        .flex_none()
                        .pl_4()
                        .pr_3()
                        .pb_1()
                        .child(
                            div()
                                .flex_1()
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(muted_fg)
                                .child(ta(cx, "history-count", [("count", n.into())])),
                        )
                        .when(!self.big && self.selected.is_some(), |d| {
                            d.child(panel_tools(
                                self.diff.read(cx).whole(),
                                &self.focus,
                                cx,
                                cx.listener(|this, whole: &bool, _, cx| {
                                    this.diff.update(cx, |d, cx| d.set_whole(*whole, cx))
                                }),
                            ))
                        }),
                )
            })
            .child(
                div()
                    .when(self.big, |d| d.flex_none())
                    .when(!self.big, |d| d.flex_1().min_h_0())
                    .border_t_1()
                    .border_color(border)
                    .child(list),
            )
            .when(self.big, |d| {
                d.child(div().flex_1().min_h_0().child(self.diff.clone()))
            })
    }
}
