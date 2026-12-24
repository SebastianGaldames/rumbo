//! Right panel for a plan of branches and commits (see `organize`): its
//! names and messages to correct, its files to move, and creating it or
//! not. The graph beside it shows how it would look.

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, IconName, Selectable as _, Sizable as _, h_flex,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rumbo_core::FileChange;

use crate::organize::{Plan, Wrong};
use crate::smooth::SmoothScroll as _;
use crate::state::{t, ta};
use crate::theme::{change_color, change_letter};

pub enum SplitEvent {
    /// The plan is not the same: draw it again.
    Changed,
    Close,
    Discard,
    Apply,
}

/// How the commits are spread.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Shape {
    Suggested,
    OneBranch,
    OneCommit,
}

struct CommitFields {
    summary: Entity<InputState>,
    body: Entity<TextareaState>,
}

struct BranchFields {
    name: Option<Entity<InputState>>,
    /// Title and description of the card to make.
    card: Option<(Entity<InputState>, Entity<TextareaState>)>,
    commits: Vec<CommitFields>,
}

pub struct SplitPanel {
    plan: Plan,
    /// As the AI proposed it.
    first: Plan,
    shape: Shape,
    fields: Vec<BranchFields>,
    /// The color of each branch in the graph.
    pub colors: Vec<Hsla>,
    pub busy: bool,
    scroll: ScrollHandle,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<SplitEvent> for SplitPanel {}

impl SplitPanel {
    pub fn new() -> Self {
        Self {
            plan: Plan::default(),
            first: Plan::default(),
            shape: Shape::Suggested,
            fields: Vec::new(),
            colors: Vec::new(),
            busy: false,
            scroll: ScrollHandle::new(),
            _subscriptions: Vec::new(),
        }
    }

    pub fn plan(&self) -> &Plan {
        &self.plan
    }

    pub fn show(&mut self, plan: Plan, w: &mut Window, cx: &mut Context<Self>) {
        self.first = plan.clone();
        self.shape = Shape::Suggested;
        self.busy = false;
        self.scroll.set_offset(point(px(0.0), px(0.0)));
        self.set(plan, w, cx);
    }

    /// Another plan, with fields of its own.
    fn set(&mut self, plan: Plan, w: &mut Window, cx: &mut Context<Self>) {
        self.plan = plan;
        self._subscriptions.clear();
        let mut fields = Vec::new();
        for (b, branch) in self.plan.branches.clone().into_iter().enumerate() {
            let name = branch.name.map(|name| {
                let input = cx.new(|cx| InputState::new(w, cx).default_value(name));
                let sub = cx.subscribe(&input, move |this, input, e: &InputEvent, cx| {
                    if matches!(e, InputEvent::Change) {
                        let text = input.read(cx).value().trim().to_string();
                        this.plan.branches[b].name = Some(text);
                        this.changed(cx);
                    }
                });
                self._subscriptions.push(sub);
                input
            });
            let card = branch.offer.filter(|o| o.wanted).map(|offer| {
                let hint = t(cx, "split-card-title");
                let title = cx.new(|cx| {
                    InputState::new(w, cx)
                        .placeholder(hint)
                        .default_value(offer.title)
                });
                let hint = t(cx, "commit-description");
                let about = cx.new(|cx| {
                    TextareaState::new(w, cx)
                        .auto_grow(1, 6)
                        .placeholder(hint)
                        .default_value(offer.description)
                });
                let on_title = cx.subscribe(&title, move |this, s, e: &InputEvent, cx| {
                    if matches!(e, InputEvent::Change)
                        && let Some(offer) = &mut this.plan.branches[b].offer
                    {
                        offer.title = s.read(cx).value().to_string();
                        cx.notify();
                    }
                });
                let on_about = cx.subscribe(&about, move |this, s, e: &InputEvent, cx| {
                    if matches!(e, InputEvent::Change)
                        && let Some(offer) = &mut this.plan.branches[b].offer
                    {
                        offer.description = s.read(cx).value().to_string();
                    }
                });
                self._subscriptions.extend([on_title, on_about]);
                (title, about)
            });
            let mut commits = Vec::new();
            for (c, commit) in branch.commits.into_iter().enumerate() {
                let hint = t(cx, "commit-summary");
                let summary = cx.new(|cx| {
                    InputState::new(w, cx)
                        .placeholder(hint)
                        .default_value(commit.summary)
                });
                let hint = t(cx, "commit-description");
                let body = cx.new(|cx| {
                    TextareaState::new(w, cx)
                        .auto_grow(1, 5)
                        .placeholder(hint)
                        .default_value(commit.body)
                });
                let on_summary = cx.subscribe(&summary, move |this, s, e: &InputEvent, cx| {
                    if matches!(e, InputEvent::Change) {
                        let text = s.read(cx).value().to_string();
                        this.plan.branches[b].commits[c].summary = text;
                        this.changed(cx);
                    }
                });
                let on_body = cx.subscribe(&body, move |this, s, e: &InputEvent, cx| {
                    if matches!(e, InputEvent::Change) {
                        let text = s.read(cx).value().to_string();
                        this.plan.branches[b].commits[c].body = text;
                    }
                });
                self._subscriptions.extend([on_summary, on_body]);
                commits.push(CommitFields { summary, body });
            }
            fields.push(BranchFields {
                name,
                card,
                commits,
            });
        }
        self.fields = fields;
        self.changed(cx);
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        cx.emit(SplitEvent::Changed);
        cx.notify();
    }

    fn reshape(&mut self, shape: Shape, w: &mut Window, cx: &mut Context<Self>) {
        if self.shape == shape {
            return;
        }
        // With what was corrected, to come back to it.
        if self.shape == Shape::Suggested {
            self.first = self.plan.clone();
        }
        self.shape = shape;
        let plan = match shape {
            Shape::Suggested => self.first.clone(),
            Shape::OneBranch => self.first.in_one_branch(),
            Shape::OneCommit => self.first.in_one_commit(),
        };
        self.set(plan, w, cx);
    }

    fn move_file(
        &mut self,
        path: &str,
        to: Option<(usize, usize)>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut plan = self.plan.clone();
        plan.move_file(path, to);
        self.set(plan, w, cx);
    }

    /// A file, and where else it can go.
    fn file(
        &self,
        file: &FileChange,
        at: Option<(usize, usize)>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (muted_fg, color) = (
            theme.muted_foreground,
            change_color(file.kind, theme.is_dark()),
        );
        let places: Vec<_> = self
            .plan
            .branches
            .iter()
            .enumerate()
            .flat_map(|(b, branch)| {
                let on = branch.name.as_deref().unwrap_or(&self.plan.at.branch);
                let commits = branch.commits.iter().enumerate();
                commits.map(move |(c, commit)| ((b, c), format!("{on}: {}", commit.summary)))
            })
            .filter(|(to, _)| Some(*to) != at)
            .collect();
        let (name, folder) = match file.path.rsplit_once('/') {
            Some((folder, name)) => (name.to_string(), format!("{folder}/")),
            None => (file.path.clone(), String::new()),
        };
        let out = at.is_some().then(|| t(cx, "split-leave-out"));
        let (path, weak) = (file.path.clone(), cx.entity().downgrade());
        h_flex()
            .h(px(24.0))
            .gap_2()
            .text_xs()
            .child(
                div()
                    .flex_none()
                    .w(px(12.0))
                    .text_color(color)
                    .font_weight(FontWeight::BOLD)
                    .child(change_letter(file.kind)),
            )
            .child(div().flex_none().max_w(px(220.0)).truncate().child(name))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(muted_fg)
                    .child(folder),
            )
            .child(
                Button::new(SharedString::from(format!("move-{}", file.path)))
                    .ghost()
                    .xsmall()
                    .icon(IconName::ChevronsUpDown)
                    .disabled(self.busy)
                    .tooltip(t(cx, "split-move"))
                    .dropdown_menu(move |mut menu, _, _| {
                        let to = places.iter().map(|(to, label)| (Some(*to), label.clone()));
                        for (to, label) in to.chain(out.clone().map(|l| (None, l))) {
                            let (weak, path) = (weak.clone(), path.clone());
                            menu =
                                menu.item(PopupMenuItem::new(label).on_click(move |_, w, cx| {
                                    weak.update(cx, |this, cx| this.move_file(&path, to, w, cx))
                                        .ok();
                                }));
                        }
                        menu
                    }),
            )
    }

    /// The card a branch is for, or the one that could be made. Nothing in
    /// a folder without a Jira.
    fn card(&self, b: usize, cx: &mut Context<Self>) -> Option<Div> {
        let cards = &self.plan.at.cards;
        let branch = &self.plan.branches[b];
        let muted_fg = cx.theme().muted_foreground;
        let line = div().text_xs().text_color(muted_fg);
        if !cards.on {
            return None;
        }
        if let Some(key) = &branch.key {
            let title = cards.title(key).unwrap_or_default();
            return Some(line.truncate().child(format!("{key} {title}")));
        }
        let none = line.child(t(cx, "split-no-card"));
        let Some(offer) = &branch.offer else {
            return Some(none);
        };
        let label = [
            ("key", offer.key.clone().into()),
            ("title", offer.title.clone().into()),
        ];
        let tick = Checkbox::new(("split-card", b))
            .small()
            .checked(offer.wanted)
            .disabled(self.busy)
            .label(ta(cx, "split-make-card", label))
            .on_click(cx.listener(move |this, on: &bool, w, cx| {
                let mut plan = this.plan.clone();
                plan.want_card(b, *on);
                this.set(plan, w, cx);
            }));
        let fields = self.fields[b].card.as_ref().map(|(title, about)| {
            v_flex()
                .gap_2()
                .child(Input::new(title).small().disabled(self.busy))
                .child(Textarea::new(about).disabled(self.busy))
        });
        Some(
            v_flex()
                .gap_1()
                .when(!offer.wanted, |d| d.child(none))
                .child(tick)
                .children(fields),
        )
    }

    fn branch(&self, b: usize, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme();
        let (muted_fg, border, card) = (theme.muted_foreground, theme.border, theme.sidebar);
        let color = self.colors.get(b).copied().unwrap_or(muted_fg);
        let (branch, fields) = (&self.plan.branches[b], &self.fields[b]);
        let head = h_flex()
            .gap_2()
            .child(Icon::new(crate::icons::BRANCH).small().text_color(color))
            .child(match &fields.name {
                Some(input) => div()
                    .flex_1()
                    .min_w_0()
                    .child(Input::new(input).small().disabled(self.busy)),
                None => div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(self.plan.at.branch.clone()),
            })
            .child(div().flex_none().text_xs().text_color(muted_fg).child(t(
                cx,
                match branch.name {
                    Some(_) => "split-new-branch",
                    None => "split-this-branch",
                },
            )));
        let commits: Vec<Div> = fields
            .commits
            .iter()
            .enumerate()
            .map(|(c, f)| {
                let files = &branch.commits[c].files;
                let rows: Vec<_> = files
                    .iter()
                    .map(|file| self.file(file, Some((b, c)), cx).into_any_element())
                    .collect();
                v_flex()
                    .gap_2()
                    .p_3()
                    .rounded_lg()
                    .border_1()
                    .border_color(border)
                    .border_l_2()
                    .bg(crate::glass::reading(card, cx))
                    .child(Input::new(&f.summary).small().disabled(self.busy))
                    .child(Textarea::new(&f.body).disabled(self.busy))
                    .child(div().text_xs().text_color(muted_fg).child(ta(
                        cx,
                        "split-files",
                        [("count", files.len().into())],
                    )))
                    .child(v_flex().children(rows))
            })
            .collect();
        v_flex()
            .gap_2()
            .child(head)
            .children(self.card(b, cx))
            .children(commits)
    }
}

impl Render for SplitPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let (bg, border, muted_fg, warning) = (
            theme.background,
            theme.border,
            theme.muted_foreground,
            theme.warning,
        );
        let sidebar = theme.sidebar;
        let counts = [
            ("branches", self.plan.new_branches().into()),
            ("commits", self.plan.commits().into()),
        ];
        let shapes = [
            (Shape::Suggested, "split-suggested"),
            (Shape::OneBranch, "split-one-branch"),
            (Shape::OneCommit, "split-one-commit"),
        ]
        .map(|(shape, id)| {
            Button::new(id)
                .ghost()
                .xsmall()
                .label(t(cx, id))
                .selected(self.shape == shape)
                .disabled(self.busy)
                .on_click(cx.listener(move |this, _, w, cx| this.reshape(shape, w, cx)))
        });
        let branches: Vec<Div> = (0..self.fields.len()).map(|b| self.branch(b, cx)).collect();
        let left: Vec<_> = self
            .plan
            .left
            .iter()
            .map(|f| self.file(f, None, cx).into_any_element())
            .collect();
        let left = (!left.is_empty()).then(|| {
            v_flex()
                .gap_1()
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(muted_fg)
                        .child(t(cx, "split-left")),
                )
                .children(left)
        });
        let wrong = self.plan.wrong().map(|w| match w {
            Wrong::Branch => "split-wrong-branch",
            Wrong::Summary => "commit-need-summary",
            Wrong::Card => "split-wrong-card",
        });
        let ends = ta(
            cx,
            "split-ends",
            [("branch", self.plan.ends_on().to_string().into())],
        );
        let main = self.plan.writes_main().then(|| {
            div().text_xs().text_color(warning).child(ta(
                cx,
                "split-main",
                [("branch", self.plan.at.branch.clone().into())],
            ))
        });
        let made = self.plan.new_cards();
        let made = (made > 0).then(|| {
            let text = ta(cx, "split-will-make", [("count", made.into())]);
            div().text_xs().text_color(warning).child(text)
        });
        let empty = self.plan.commits() == 0;
        v_flex()
            .size_full()
            .bg(crate::glass::surface(bg, cx))
            .child(
                h_flex()
                    .flex_none()
                    .gap_2()
                    .px_4()
                    .pt_3()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_base()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(ta(cx, "split-title", counts)),
                    )
                    .child(
                        Button::new("split-close")
                            .ghost()
                            .xsmall()
                            .icon(IconName::Close)
                            .tooltip(t(cx, "close-panel"))
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(SplitEvent::Close))),
                    ),
            )
            .child(
                div()
                    .flex_none()
                    .px_4()
                    .py_1()
                    .text_xs()
                    .text_color(muted_fg)
                    .child(t(cx, "split-about")),
            )
            .child(h_flex().flex_none().px_3().pb_2().gap_1().children(shapes))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(
                        v_flex()
                            .id("split")
                            .size_full()
                            .overflow_y_scroll()
                            .track_scroll(&self.scroll)
                            .px_4()
                            .pb_4()
                            .gap_5()
                            .children(branches)
                            .children(left),
                    )
                    .smooth_scrollbar(&self.scroll),
            )
            .child(
                v_flex()
                    .flex_none()
                    .p_3()
                    .gap_2()
                    .bg(crate::glass::reading(sidebar, cx))
                    .border_t_1()
                    .border_color(border)
                    .children(main)
                    .children(made)
                    .child(div().text_xs().text_color(muted_fg).child(match wrong {
                        Some(id) => t(cx, id),
                        None => ends,
                    }))
                    .child(
                        h_flex()
                            .gap_2()
                            .justify_end()
                            .child(
                                Button::new("split-discard")
                                    .outline()
                                    .small()
                                    .label(t(cx, "split-discard"))
                                    .disabled(self.busy)
                                    .on_click(
                                        cx.listener(|_, _, _, cx| cx.emit(SplitEvent::Discard)),
                                    ),
                            )
                            .child(
                                Button::new("split-apply")
                                    .primary()
                                    .small()
                                    .icon(IconName::Check)
                                    .label(t(cx, if self.busy { "working" } else { "split-apply" }))
                                    .loading(self.busy)
                                    .disabled(self.busy || empty || wrong.is_some())
                                    .when(!self.busy, |b| {
                                        b.on_click(
                                            cx.listener(|_, _, _, cx| cx.emit(SplitEvent::Apply)),
                                        )
                                    }),
                            ),
                    ),
            )
    }
}
