//! Right panel comparing two branches: the commits each one has that the
//! other lacks, the files that differ, and the diff of the chosen file.

use std::path::PathBuf;
use std::rc::Rc;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::{ActiveTheme as _, IconName, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use rumbo_core::history::Comparison;
use rumbo_core::{Commit, FileChange};

use crate::diff_tools::{file_button, open_large, panel_tools};
use crate::diff_view::DiffView;
use crate::smooth::SmoothScroll as _;
use crate::state::{i18n, t, ta};
use crate::theme::{change_color, change_letter};

pub enum CompareEvent {
    Close,
    /// Show this commit in the graph.
    Reveal(String),
}

enum State {
    Empty,
    Loading,
    Ready(Rc<Comparison>),
    Failed(String),
}

pub struct ComparePanel {
    repo: PathBuf,
    /// Branches to pick from.
    branches: Rc<Vec<String>>,
    a: String,
    b: String,
    state: State,
    file: Option<usize>,
    diff: Entity<DiffView>,
    /// The diff takes the whole repository view.
    big: bool,
    /// Enlarging starts from here, since the diff is not on screen.
    focus: FocusHandle,
    scroll: ScrollHandle,
    generation: u64,
}

impl EventEmitter<CompareEvent> for ComparePanel {}

impl ComparePanel {
    /// The diff shows only while large.
    pub fn set_big(&mut self, big: bool, cx: &mut Context<Self>) {
        self.big = big;
        cx.notify();
        self.diff.update(cx, |d, cx| d.set_big(big, cx));
    }

    pub fn new(repo: PathBuf, cx: &mut Context<Self>) -> Self {
        Self {
            repo,
            branches: Rc::new(Vec::new()),
            a: String::new(),
            b: String::new(),
            state: State::Empty,
            file: None,
            diff: cx.new(DiffView::new),
            big: false,
            focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            generation: 0,
        }
    }

    pub fn set_branches(&mut self, branches: Vec<String>) {
        self.branches = Rc::new(branches);
    }

    /// Compares `a` (usually the current branch) with `b`.
    pub fn show(&mut self, a: String, b: String, cx: &mut Context<Self>) {
        self.a = a.clone();
        self.b = b.clone();
        self.file = None;
        self.diff.update(cx, |d, cx| d.clear(cx));
        if a.is_empty() || b.is_empty() {
            self.state = State::Empty;
            cx.notify();
            return;
        }
        self.generation += 1;
        let generation = self.generation;
        self.state = State::Loading;
        let repo = self.repo.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { rumbo_core::history::compare(&repo, &a, &b) })
                .await;
            this.update(cx, |this, cx| {
                if this.generation != generation {
                    return;
                }
                match result {
                    Ok(cmp) => {
                        let any = !cmp.files.is_empty();
                        this.state = State::Ready(Rc::new(cmp));
                        if any {
                            this.select_file(0, cx);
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

    /// Reads the comparison again (after a fetch or a commit).
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        let (a, b) = (self.a.clone(), self.b.clone());
        self.show(a, b, cx);
    }

    fn swap(&mut self, cx: &mut Context<Self>) {
        let (a, b) = (self.b.clone(), self.a.clone());
        self.show(a, b, cx);
    }

    fn select_file(&mut self, index: usize, cx: &mut Context<Self>) {
        let State::Ready(cmp) = &self.state else {
            return;
        };
        let Some(file) = cmp.files.get(index).cloned() else {
            return;
        };
        self.file = Some(index);
        let repo = self.repo.clone();
        let (a, b) = (cmp.a_id.clone(), cmp.b_id.clone());
        let note = format!("{} → {}", self.a, self.b);
        let target = file.clone();
        self.diff.update(cx, |d, cx| {
            d.load(
                file,
                Some(note),
                move || rumbo_core::history::between_file_diff(&repo, &a, &b, &target),
                cx,
            )
        });
        cx.notify();
    }

    fn picker(&self, side: usize, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let value = if side == 0 { &self.a } else { &self.b };
        let label = if value.is_empty() {
            t(cx, "compare-pick")
        } else {
            value.clone()
        };
        let branches = self.branches.clone();
        let chosen = value.clone();
        let weak = cx.entity().downgrade();
        Button::new(("compare-pick", side))
            .outline()
            .small()
            .label(label)
            .dropdown_caret(true)
            .dropdown_menu(move |mut menu, _, _| {
                for name in branches.iter() {
                    let (weak, name) = (weak.clone(), name.clone());
                    menu = menu.item(
                        PopupMenuItem::new(name.clone())
                            .checked(name == chosen)
                            .on_click(move |_, _, cx| {
                                let name = name.clone();
                                weak.update(cx, |this, cx| {
                                    let (a, b) = if side == 0 {
                                        (name, this.b.clone())
                                    } else {
                                        (this.a.clone(), name)
                                    };
                                    this.show(a, b, cx);
                                })
                                .ok();
                            }),
                    );
                }
                menu.max_h(px(360.0)).scrollable(true)
            })
    }

    fn commit_rows(
        &self,
        id: &'static str,
        title: String,
        commits: &[Commit],
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (muted_fg, hover) = (theme.muted_foreground, theme.list_hover);
        let mono = theme.mono_font_family.clone();
        let strings = i18n(cx);
        let rows: Vec<_> = commits
            .iter()
            .take(200)
            .enumerate()
            .map(|(i, c)| {
                let commit_id = c.id.clone();
                h_flex()
                    .id((id, i))
                    .px_4()
                    .h(px(24.0))
                    .gap_2()
                    .text_sm()
                    .cursor_pointer()
                    .hover(move |s| s.bg(hover))
                    .on_click(cx.listener(move |_, _, _, cx| {
                        cx.emit(CompareEvent::Reveal(commit_id.clone()))
                    }))
                    .child(
                        div()
                            .flex_none()
                            .w(px(56.0))
                            .text_xs()
                            .font_family(mono.clone())
                            .text_color(muted_fg)
                            .child(c.short_id().to_string()),
                    )
                    .child(div().flex_1().min_w_0().truncate().child(c.subject.clone()))
                    .child(
                        div()
                            .flex_none()
                            .text_xs()
                            .text_color(muted_fg)
                            .child(strings.ago(c.time)),
                    )
            })
            .collect();
        v_flex()
            .child(section_title(title, muted_fg))
            .when(commits.is_empty(), |d| {
                d.child(
                    div()
                        .px_4()
                        .pb_1()
                        .text_xs()
                        .text_color(muted_fg)
                        .child(t(cx, "compare-none")),
                )
            })
            .children(rows)
    }

    fn file_rows(&self, files: &[FileChange], cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let dark = theme.is_dark();
        let (muted_fg, hover, active) =
            (theme.muted_foreground, theme.list_hover, theme.list_active);
        let rows: Vec<_> = files
            .iter()
            .enumerate()
            .map(|(i, f)| {
                let selected = self.file == Some(i);
                let color = change_color(f.kind, dark);
                h_flex()
                    .id(("compare-file", i))
                    .px_4()
                    .h(px(24.0))
                    .gap_2()
                    .text_sm()
                    .cursor_pointer()
                    .when(selected, |d| d.bg(active))
                    .when(!selected, |d| d.hover(move |s| s.bg(hover)))
                    .on_click(cx.listener(move |this, _, _, cx| this.select_file(i, cx)))
                    .child(
                        div()
                            .flex_none()
                            .w(px(14.0))
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .text_color(color)
                            .child(change_letter(f.kind)),
                    )
                    .child(div().flex_1().min_w_0().truncate().child(f.path.clone()))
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
            .child(
                h_flex()
                    .pr_3()
                    .child(
                        section_title(
                            ta(cx, "compare-files", [("count", files.len().into())]),
                            muted_fg,
                        )
                        .flex_1(),
                    )
                    .when(!self.big && self.file.is_some(), |d| {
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
            .when(files.is_empty(), |d| {
                d.child(
                    div()
                        .px_4()
                        .pb_1()
                        .text_xs()
                        .text_color(muted_fg)
                        .child(t(cx, "compare-same-files")),
                )
            })
            .children(rows)
    }
}

fn section_title(title: String, color: Hsla) -> Div {
    div()
        .px_4()
        .pt_2()
        .pb_1()
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(color)
        .child(title.to_uppercase())
}

impl Render for ComparePanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let (bg, fg, muted_fg, danger, border) = (
            theme.background,
            theme.foreground,
            theme.muted_foreground,
            theme.danger,
            theme.border,
        );
        let header = h_flex()
            .flex_none()
            .gap_2()
            .px_4()
            .pt_3()
            .pb_2()
            .child(
                div()
                    .flex_1()
                    .text_base()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(fg)
                    .child(t(cx, "compare-title")),
            )
            .child(
                Button::new("close-compare")
                    .ghost()
                    .xsmall()
                    .icon(IconName::Close)
                    .tooltip(t(cx, "close-panel"))
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(CompareEvent::Close))),
            );
        let pickers = h_flex()
            .flex_none()
            .px_4()
            .pb_2()
            .gap_2()
            .child(self.picker(0, cx))
            .child(
                Button::new("compare-swap")
                    .ghost()
                    .xsmall()
                    .icon(IconName::Replace)
                    .tooltip(t(cx, "compare-swap"))
                    .on_click(cx.listener(|this, _, _, cx| this.swap(cx))),
            )
            .child(self.picker(1, cx));
        let body: AnyElement = match &self.state {
            State::Empty => div()
                .px_4()
                .text_sm()
                .text_color(muted_fg)
                .child(t(cx, "compare-pick-both"))
                .into_any_element(),
            State::Loading => crate::skeletons::list(5),
            State::Failed(e) => div()
                .px_4()
                .text_sm()
                .text_color(danger)
                .child(e.clone())
                .into_any_element(),
            State::Ready(cmp) => {
                let cmp = cmp.clone();
                let summary = ta(
                    cx,
                    "compare-summary",
                    [
                        ("a", self.a.clone().into()),
                        ("b", self.b.clone().into()),
                        ("ahead", cmp.only_a.len().into()),
                        ("behind", cmp.only_b.len().into()),
                    ],
                );
                let only_a = ta(
                    cx,
                    "compare-only",
                    [
                        ("name", self.a.clone().into()),
                        ("count", cmp.only_a.len().into()),
                    ],
                );
                let only_b = ta(
                    cx,
                    "compare-only",
                    [
                        ("name", self.b.clone().into()),
                        ("count", cmp.only_b.len().into()),
                    ],
                );
                v_flex()
                    .when(self.big, |d| d.flex_none().max_h(relative(0.55)))
                    .when(!self.big, |d| d.flex_1().min_h_0())
                    .child(
                        div()
                            .px_4()
                            .pb_2()
                            .text_xs()
                            .text_color(muted_fg)
                            .child(summary),
                    )
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .min_h_0()
                            .border_t_1()
                            .border_color(border)
                            .child(
                                v_flex()
                                    .id("compare-list")
                                    .size_full()
                                    .overflow_y_scroll()
                                    .track_scroll(&self.scroll)
                                    .pb_2()
                                    .child(self.commit_rows("only-a", only_a, &cmp.only_a, cx))
                                    .child(self.commit_rows("only-b", only_b, &cmp.only_b, cx))
                                    .child(self.file_rows(&cmp.files, cx)),
                            )
                            .smooth_scrollbar(&self.scroll),
                    )
                    .into_any_element()
            }
        };
        v_flex()
            .size_full()
            .bg(crate::glass::surface(bg, cx))
            .track_focus(&self.focus)
            .child(header)
            .child(pickers)
            .child(body)
            .when(self.big && matches!(self.state, State::Ready(_)), |d| {
                d.child(div().flex_1().min_h_0().child(self.diff.clone()))
            })
    }
}
