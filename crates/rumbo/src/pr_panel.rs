//! Right panel for a pull request (or GitLab merge request): its title,
//! state, branches, review and checks, what can be done with it, and four
//! tabs: the conversation (`pr_talk`), commits, files with their diffs and
//! checks.

use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::TextareaState;
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, IconName, Sizable as _, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use rumbo_core::forge::{
    Action, Checks, Forge, ForgeError, MergeState, PrDetail, PrState, PullRequest, Review,
};

use crate::diff_tools::{file_button, files_summary, open_large, panel_tools};
use crate::diff_view::DiffView;
use crate::smooth::SmoothScroll as _;
use crate::state::{i18n, t, ta};
use crate::theme::{change_color, change_letter};

#[path = "pr_talk.rs"]
mod pr_talk;

#[derive(Clone)]
pub enum PrEvent {
    Close,
    /// Show this commit in the graph.
    Reveal(String),
    /// Check out the pull request's branch.
    Checkout(u64),
    /// The pull request was read in full.
    Read,
    Act(Action),
    /// Ask how to merge it.
    Merge,
    Edit,
    DeleteBranch,
    /// Run these failed workflow runs again.
    Rerun(Vec<u64>),
}

enum State {
    Loading,
    Ready(Rc<PrDetail>),
    Failed(ForgeError),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TabKind {
    Talk,
    Commits,
    Files,
    Checks,
}

pub struct PrPanel {
    repo: PathBuf,
    forge: Option<Forge>,
    /// What the list knew, shown while the rest loads.
    summary: Option<PullRequest>,
    state: State,
    tab: TabKind,
    file: Option<usize>,
    diff: Entity<DiffView>,
    /// The diff takes the whole repository view.
    big: bool,
    /// Enlarging starts from here, since the diff is not on screen.
    focus: FocusHandle,
    scroll: ScrollHandle,
    generation: u64,
    /// The comment being written, and those left half way in others.
    comment: Entity<TextareaState>,
    unsent: HashMap<u64, SharedString>,
    /// The repository is busy (a checkout is running).
    pub busy: bool,
}

impl EventEmitter<PrEvent> for PrPanel {}

/// Color and message id of a pull request's state.
pub fn state_look(pr: &PullRequest, cx: &App) -> (Hsla, &'static str) {
    let theme = cx.theme();
    match (pr.state, pr.draft) {
        (PrState::Merged, _) => (hsla(270.0 / 360.0, 0.55, 0.58, 1.0), "pr-state-merged"),
        (PrState::Closed, _) => (theme.danger, "pr-state-closed"),
        (PrState::Open, true) => (theme.muted_foreground, "pr-state-draft"),
        (PrState::Open, false) => (theme.success, "pr-state-open"),
    }
}

/// Color, icon and message id of the checks.
pub fn checks_look(checks: Checks, cx: &App) -> Option<(Hsla, IconName, &'static str)> {
    let theme = cx.theme();
    match checks {
        Checks::None => None,
        Checks::Passing => Some((theme.success, IconName::CircleCheck, "pr-checks-passing")),
        Checks::Failing => Some((theme.danger, IconName::CircleX, "pr-checks-failing")),
        Checks::Cancelled => Some((
            theme.warning,
            IconName::TriangleAlert,
            "pr-checks-cancelled",
        )),
        Checks::Pending => Some((theme.warning, IconName::Loader, "pr-checks-pending")),
    }
}

/// Color, icon and message id of the review.
fn review_look(review: Review, cx: &App) -> Option<(Hsla, IconName, &'static str)> {
    let theme = cx.theme();
    match review {
        Review::None => None,
        Review::Approved => Some((theme.success, IconName::Check, "pr-review-approved")),
        Review::ChangesRequested => {
            Some((theme.danger, IconName::TriangleAlert, "pr-review-changes"))
        }
        Review::Required => Some((theme.warning, IconName::Eye, "pr-review-required")),
    }
}

/// A small colored label.
pub fn chip(color: Hsla, icon: Option<IconName>, text: String) -> Div {
    h_flex()
        .flex_none()
        .gap_1()
        .px_1p5()
        .py(px(1.0))
        .rounded_md()
        .border_1()
        .border_color(color.opacity(0.45))
        .bg(color.opacity(0.10))
        .text_xs()
        .text_color(color)
        .when_some(icon, |d, i| {
            d.child(Icon::new(i).xsmall().text_color(color))
        })
        .child(text)
}

impl PrPanel {
    /// The diff shows only while large.
    pub fn set_big(&mut self, big: bool, cx: &mut Context<Self>) {
        self.big = big;
        cx.notify();
        self.diff.update(cx, |d, cx| d.set_big(big, cx));
    }

    pub fn new(repo: PathBuf, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let comment = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(2, 8)
                .placeholder(t(cx, "pr-comment-placeholder"))
        });
        // Its buttons depend on whether something is written.
        cx.observe(&comment, |_, _, cx| cx.notify()).detach();
        Self {
            repo,
            forge: None,
            summary: None,
            state: State::Loading,
            tab: TabKind::Talk,
            file: None,
            diff: cx.new(DiffView::new),
            big: false,
            focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            generation: 0,
            comment,
            unsent: HashMap::new(),
            busy: false,
        }
    }

    /// The pull request shown, if any.
    pub fn number(&self) -> Option<u64> {
        self.summary.as_ref().map(|p| p.number)
    }

    /// Everything about the pull request shown, once read.
    pub fn detail(&self) -> Option<Rc<PrDetail>> {
        match &self.state {
            State::Ready(d) => Some(d.clone()),
            _ => None,
        }
    }

    /// Changes the comment box to another pull request's text.
    pub fn swap_comment(&mut self, to: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(from) = self.number().filter(|n| *n != to) else {
            return;
        };
        let text = self.comment.read(cx).value();
        self.unsent.insert(from, text);
        let text = self.unsent.remove(&to).unwrap_or_default();
        self.comment
            .update(cx, |s, cx| s.set_value(text, window, cx));
    }

    /// Reads a pull request in the background (`gh pr view`, `gh pr diff`).
    pub fn show(&mut self, forge: Forge, pr: PullRequest, cx: &mut Context<Self>) {
        let same = self.number() == Some(pr.number);
        self.forge = Some(forge.clone());
        let number = pr.number;
        self.summary = Some(pr);
        if !same {
            self.tab = TabKind::Talk;
            self.file = None;
            self.diff.update(cx, |d, cx| d.clear(cx));
        }
        // Reading it again keeps what is on screen until the news arrive.
        if !same || self.detail().is_none() {
            self.state = State::Loading;
        }
        self.generation += 1;
        let generation = self.generation;
        let repo = self.repo.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { rumbo_core::forge::view(&forge, &repo, number) })
                .await;
            this.update(cx, |this, cx| {
                if this.generation != generation {
                    return;
                }
                match result {
                    Ok(detail) => {
                        this.summary = Some(detail.pr.clone());
                        this.state = State::Ready(Rc::new(detail));
                        cx.emit(PrEvent::Read);
                        let keep = this.file;
                        this.file = None;
                        if this.tab == TabKind::Files {
                            this.select_file(keep.unwrap_or(0), cx);
                        }
                    }
                    Err(e) => this.state = State::Failed(e),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Reads the shown pull request again.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        if let (Some(forge), Some(pr)) = (self.forge.clone(), self.summary.clone()) {
            self.show(forge, pr, cx);
        }
    }

    fn set_tab(&mut self, tab: TabKind, cx: &mut Context<Self>) {
        self.tab = tab;
        if tab == TabKind::Files && self.file.is_none() {
            self.select_file(0, cx);
        }
        cx.notify();
    }

    fn select_file(&mut self, index: usize, cx: &mut Context<Self>) {
        let State::Ready(detail) = &self.state else {
            return;
        };
        let Some(file) = detail.files.get(index).cloned() else {
            return;
        };
        self.file = Some(index);
        let diff = file.diff.clone();
        self.diff
            .update(cx, |d, cx| d.load(file.change, None, move || Ok(diff), cx));
        cx.notify();
    }

    fn render_header(&self, pr: Option<&PullRequest>, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme();
        let fg = theme.foreground;
        let title = pr.map(|p| p.title.clone()).unwrap_or_default();
        h_flex()
            .flex_none()
            .items_start()
            .gap_2()
            .px_4()
            .pt_3()
            .pb_1()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_base()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(fg)
                    .child(title),
            )
            .child(
                Button::new("close-pr")
                    .ghost()
                    .xsmall()
                    .icon(IconName::Close)
                    .tooltip(t(cx, "close-panel"))
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(PrEvent::Close))),
            )
    }

    fn render_meta(&self, pr: &PullRequest, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme();
        let (muted_fg, fg, muted) = (theme.muted_foreground, theme.foreground, theme.muted);
        let mono = theme.mono_font_family.clone();
        let strings = i18n(cx);
        let (state_color, state_id) = state_look(pr, cx);
        let branch = |name: String| {
            div()
                .px_1p5()
                .rounded_sm()
                .bg(muted)
                .font_family(mono.clone())
                .text_color(fg)
                .truncate()
                .child(name)
        };
        let checks = checks_look(pr.checks, cx);
        let review = review_look(pr.review, cx);
        let clash = pr.state == PrState::Open
            && self
                .detail()
                .is_some_and(|d| d.merge == MergeState::Conflicts);
        let danger = theme.danger;
        let again = match self.detail() {
            Some(d) if d.pr.state == PrState::Open => pr_talk::to_rerun(&d),
            _ => Vec::new(),
        };
        let approvals = pr.approvals.filter(|n| *n > 0);
        v_flex()
            .flex_none()
            .px_4()
            .pb_2()
            .gap_2()
            .text_xs()
            .child(
                h_flex()
                    .gap_2()
                    .flex_wrap()
                    .child(chip(state_color, None, t(cx, state_id)))
                    .child(div().text_color(muted_fg).child(format!(
                        "#{} · {}",
                        pr.number,
                        ta(
                            cx,
                            "pr-opened-by",
                            [
                                ("author", pr.author.clone().into()),
                                ("when", strings.ago(pr.created).into()),
                            ],
                        )
                    ))),
            )
            .child(
                h_flex()
                    .gap_1p5()
                    .min_w_0()
                    .child(branch(pr.head.clone()))
                    .child(
                        Icon::new(IconName::ArrowRight)
                            .xsmall()
                            .text_color(muted_fg),
                    )
                    .child(branch(pr.base.clone())),
            )
            .when(checks.is_some() || review.is_some() || clash, |d| {
                d.child(
                    h_flex()
                        .gap_2()
                        .flex_wrap()
                        .when_some(review, |d, (c, i, id)| d.child(chip(c, Some(i), t(cx, id))))
                        .when_some(approvals, |d, n| {
                            d.child(div().text_color(muted_fg).child(ta(
                                cx,
                                "pr-approvals",
                                [("count", n.into())],
                            )))
                        })
                        .when_some(checks, |d, (c, i, id)| d.child(chip(c, Some(i), t(cx, id))))
                        .when(!again.is_empty(), |d| {
                            d.child(
                                Button::new("pr-retry")
                                    .outline()
                                    .xsmall()
                                    .icon(Icon::new(crate::icons::RELOAD))
                                    .label(t(cx, "pr-retry"))
                                    .tooltip(ta(cx, "pr-rerun", [("count", again.len().into())]))
                                    .disabled(self.busy)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        // Where they are seen running.
                                        this.tab = TabKind::Checks;
                                        cx.emit(PrEvent::Rerun(again.clone()));
                                        cx.notify();
                                    })),
                            )
                        })
                        .when(clash, |d| {
                            let icon = Some(IconName::TriangleAlert);
                            d.child(chip(danger, icon, t(cx, "pr-conflicts")))
                        }),
                )
            })
            .child(self.render_actions(pr, cx))
    }

    fn render_actions(&self, pr: &PullRequest, cx: &mut Context<Self>) -> Div {
        let number = pr.number;
        let open = pr.state == PrState::Open;
        let ready = self.detail().is_some();
        let act = |id: &'static str, label: &str| {
            Button::new(id)
                .small()
                .label(t(cx, label))
                .disabled(self.busy || !ready)
        };
        h_flex()
            .gap_2()
            .pt_1()
            .when(open && !pr.draft, |d| {
                d.child(
                    act("pr-merge", "pr-merge")
                        .primary()
                        .icon(Icon::new(crate::icons::MERGE))
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(PrEvent::Merge))),
                )
            })
            .when(open && pr.draft, |d| {
                d.child(
                    act("pr-ready", "pr-ready")
                        .primary()
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(PrEvent::Act(Action::Ready)))),
                )
            })
            .when(open, |d| {
                d.child(
                    Button::new("pr-checkout")
                        .small()
                        .outline()
                        .icon(IconName::Network)
                        .label(t(cx, "pr-checkout"))
                        .tooltip(ta(
                            cx,
                            "pr-checkout-tip",
                            [("branch", pr.head.clone().into())],
                        ))
                        .disabled(self.busy)
                        .on_click(
                            cx.listener(move |_, _, _, cx| cx.emit(PrEvent::Checkout(number))),
                        ),
                )
            })
            .when(!open, |d| {
                d.child(
                    act("pr-delete-branch", "pr-delete-branch")
                        .outline()
                        .icon(IconName::Delete)
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(PrEvent::DeleteBranch))),
                )
            })
            .child(self.render_more(pr, ready, cx))
    }

    /// The rest of what can be done, in a menu.
    fn render_more(
        &self,
        pr: &PullRequest,
        ready: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let mut items: Vec<(&str, PrEvent)> = vec![("pr-edit", PrEvent::Edit)];
        match pr.state {
            PrState::Open => {
                if !pr.draft {
                    items.push(("pr-to-draft", PrEvent::Act(Action::Draft)));
                }
                items.push(("pr-close", PrEvent::Act(Action::Close)));
            }
            PrState::Closed => items.push(("pr-reopen", PrEvent::Act(Action::Reopen))),
            PrState::Merged => {}
        }
        let items: Vec<(String, PrEvent)> =
            items.into_iter().map(|(id, e)| (t(cx, id), e)).collect();
        let off = self.busy || !ready;
        let (browser, url) = (t(cx, "pr-open-browser"), pr.url.clone());
        let weak = cx.entity().downgrade();
        Button::new("pr-more")
            .small()
            .outline()
            .icon(IconName::Ellipsis)
            .tooltip(t(cx, "pr-more"))
            .dropdown_menu(move |menu, _, _| {
                let url = url.clone();
                let mut menu = menu.item(
                    PopupMenuItem::new(browser.clone())
                        .disabled(url.is_empty())
                        .on_click(move |_, _, cx| cx.open_url(&url)),
                );
                for (label, event) in &items {
                    let (weak, event) = (weak.clone(), event.clone());
                    menu = menu.item(PopupMenuItem::new(label.clone()).disabled(off).on_click(
                        move |_, _, cx| {
                            weak.update(cx, |_, cx| cx.emit(event.clone())).ok();
                        },
                    ));
                }
                menu
            })
    }

    fn scrolled(&self, id: &'static str, child: impl IntoElement, _cx: &App) -> AnyElement {
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .child(
                div()
                    .id(id)
                    .size_full()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .child(child),
            )
            .smooth_scrollbar(&self.scroll)
            .into_any_element()
    }

    fn render_commits(&self, detail: &PrDetail, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let (muted_fg, hover) = (theme.muted_foreground, theme.list_hover);
        let mono = theme.mono_font_family.clone();
        let strings = i18n(cx);
        let rows: Vec<_> = detail
            .commits
            .iter()
            .enumerate()
            .map(|(i, c)| {
                let id = c.id.clone();
                h_flex()
                    .id(("pr-commit", i))
                    .px_4()
                    .py_1()
                    .gap_2()
                    .text_sm()
                    .cursor_pointer()
                    .hover(move |s| s.bg(hover))
                    .on_click(cx.listener(move |_, _, _, cx| cx.emit(PrEvent::Reveal(id.clone()))))
                    .child(
                        div()
                            .flex_none()
                            .w(px(56.0))
                            .text_xs()
                            .font_family(mono.clone())
                            .text_color(muted_fg)
                            .child(c.short_id().to_string()),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(div().truncate().child(c.subject.clone()))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(muted_fg)
                                    .truncate()
                                    .child(format!("{} · {}", c.author, strings.ago(c.time))),
                            ),
                    )
            })
            .collect();
        let empty = detail.commits.is_empty();
        self.scrolled(
            "pr-commits",
            v_flex()
                .py_2()
                .when(empty, |d| {
                    d.child(
                        div()
                            .px_4()
                            .text_sm()
                            .text_color(muted_fg)
                            .child(t(cx, "pr-no-commits")),
                    )
                })
                .when(!empty, |d| {
                    d.child(
                        div()
                            .px_4()
                            .pb_1()
                            .text_xs()
                            .text_color(muted_fg)
                            .child(t(cx, "pr-commits-hint")),
                    )
                })
                .children(rows),
            cx,
        )
    }

    fn render_files(&self, detail: &PrDetail, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let dark = theme.is_dark();
        let (muted_fg, hover, active, border, danger) = (
            theme.muted_foreground,
            theme.list_hover,
            theme.list_active,
            theme.border,
            theme.danger,
        );
        let rows: Vec<_> = detail
            .files
            .iter()
            .enumerate()
            .map(|(i, f)| {
                let selected = self.file == Some(i);
                let color = change_color(f.change.kind, dark);
                let (add, del) = (
                    change_color(rumbo_core::ChangeKind::Added, dark),
                    change_color(rumbo_core::ChangeKind::Deleted, dark),
                );
                h_flex()
                    .id(("pr-file", i))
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
                            .child(change_letter(f.change.kind)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(f.change.path.clone()),
                    )
                    .when(f.added > 0, |d| {
                        d.child(
                            div()
                                .text_xs()
                                .text_color(add)
                                .child(format!("+{}", f.added)),
                        )
                    })
                    .when(f.removed > 0, |d| {
                        d.child(
                            div()
                                .text_xs()
                                .text_color(del)
                                .child(format!("−{}", f.removed)),
                        )
                    })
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
        let error = detail.diff_error.as_ref().map(|e| {
            div()
                .px_4()
                .py_2()
                .text_sm()
                .text_color(danger)
                .child(crate::pr_text::forge_problem_text(e, cx))
        });
        let empty = detail.files.is_empty() && error.is_none();
        let kinds = detail.files.iter().map(|f| f.change.kind);
        let top = h_flex()
            .flex_none()
            .h(px(34.0))
            .pl_4()
            .pr_3()
            .justify_between()
            .child(files_summary(kinds, cx))
            .when(!self.big && self.file.is_some(), |d| {
                d.child(panel_tools(
                    self.diff.read(cx).whole(),
                    &self.focus,
                    cx,
                    cx.listener(|this, whole: &bool, _, cx| {
                        this.diff.update(cx, |d, cx| d.set_whole(*whole, cx))
                    }),
                ))
            });
        v_flex()
            .flex_1()
            .min_h_0()
            .when(!detail.files.is_empty(), |d| d.child(top))
            .child(
                div()
                    .relative()
                    .when(self.big, |d| d.flex_none().max_h(relative(0.4)))
                    .when(!self.big, |d| d.flex_1().min_h_0())
                    .child(
                        v_flex()
                            .id("pr-files")
                            .when(self.big, |d| d.max_h(px(260.0)))
                            .when(!self.big, |d| d.size_full())
                            .overflow_y_scroll()
                            .track_scroll(&self.scroll)
                            .py_1()
                            .children(error)
                            .when(empty, |d| {
                                d.child(
                                    div()
                                        .px_4()
                                        .text_sm()
                                        .text_color(muted_fg)
                                        .child(t(cx, "pr-no-files")),
                                )
                            })
                            .children(rows),
                    )
                    .smooth_scrollbar(&self.scroll),
            )
            .when(self.big, |d| {
                d.child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .border_t_1()
                        .border_color(border)
                        .child(self.diff.clone()),
                )
            })
            .into_any_element()
    }
}

impl Render for PrPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let (bg, muted_fg, danger) = (theme.background, theme.muted_foreground, theme.danger);
        let pr = self.summary.clone();
        let mut panel = v_flex()
            .size_full()
            .bg(crate::glass::surface(bg, cx))
            .track_focus(&self.focus)
            .child(self.render_header(pr.as_ref(), cx));
        if let Some(pr) = &pr {
            panel = panel.child(self.render_meta(pr, cx));
        }
        match &self.state {
            State::Loading => panel = panel.child(crate::skeletons::lines(8)),
            State::Failed(e) => {
                let text = crate::pr_text::forge_problem_text(e, cx);
                panel = panel.child(
                    v_flex()
                        .px_4()
                        .py_2()
                        .gap_1()
                        .child(div().text_sm().text_color(danger).child(text))
                        .child(
                            div()
                                .text_xs()
                                .text_color(muted_fg)
                                .child(e.raw.lines().next().unwrap_or_default().to_string()),
                        ),
                )
            }
            State::Ready(detail) => {
                let detail = detail.clone();
                let tab = self.tab;
                let index = match tab {
                    TabKind::Talk => 0,
                    TabKind::Commits => 1,
                    TabKind::Files => 2,
                    TabKind::Checks => 3,
                };
                let weak = cx.entity().downgrade();
                let bar = TabBar::new("pr-tabs")
                    .underline()
                    .small()
                    .px_2()
                    .selected_index(index)
                    .on_click(move |ix: &usize, _, cx| {
                        let tab = match ix {
                            0 => TabKind::Talk,
                            1 => TabKind::Commits,
                            2 => TabKind::Files,
                            _ => TabKind::Checks,
                        };
                        weak.update(cx, |this, cx| this.set_tab(tab, cx)).ok();
                    })
                    .child(Tab::new().label(ta(
                        cx,
                        "pr-tab-talk",
                        [("count", detail.talk.len().into())],
                    )))
                    .child(Tab::new().label(ta(
                        cx,
                        "pr-tab-commits",
                        [("count", detail.commits.len().into())],
                    )))
                    .child(Tab::new().label(ta(
                        cx,
                        "pr-tab-files",
                        [("count", detail.files.len().into())],
                    )))
                    .child(Tab::new().label(ta(
                        cx,
                        "pr-tab-checks",
                        [("count", detail.checks.len().into())],
                    )));
                let body = match tab {
                    TabKind::Talk => self.render_talk(&detail, cx),
                    TabKind::Checks => self.render_checks(&detail, cx),
                    TabKind::Commits => self.render_commits(&detail, cx),
                    TabKind::Files => self.render_files(&detail, cx),
                };
                panel = panel.child(div().flex_none().child(bar)).child(body);
            }
        }
        panel
    }
}
