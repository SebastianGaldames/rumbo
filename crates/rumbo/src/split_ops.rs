//! A plan of branches and commits (see `organize`) in the repository view:
//! drawn in the graph's place as it would look, on top of the latest real
//! commits, while its panel is open, and made real when the person agrees
//! (or at once, if they chose that).

use std::rc::Rc;

use gpui_kit::component::{ActiveTheme as _, Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rumbo_core::account::AccountError;
use rumbo_core::jira::{Login, NewCard, Stage};
use rumbo_core::{Error, RefKind, RepoSnapshot};
use rumbo_graph::{Graph, Options, branch_of};

use super::{RepoView, Right};
use crate::changes::ChangesEvent;
use crate::graph_paint::{self, CommitPaint, ROW_HEIGHT, graph_width};
use crate::ops::{notify_info, notify_ok, show_error};
use crate::organize::{Offer, Plan, Stopped};
use crate::smooth::SmoothScroll as _;
use crate::split_panel::SplitEvent;
use crate::state::{i18n, now, settings, t, ta};
use crate::theme::{author_color, initials, slot_color};

/// The plan drawn.
pub struct Preview {
    snap: RepoSnapshot,
    graph: Graph,
    /// The first commits, which do not exist yet.
    new: usize,
}

/// Makes the card the person ticked, assigned to them and in progress, as
/// its branch is made next; gives its key.
fn make_card(login: &Login, offer: &Offer) -> Result<String, AccountError> {
    let kind = login.card_types(&offer.project)?.into_iter().next();
    let kind = kind.ok_or_else(|| AccountError::Other(offer.project.clone()))?;
    let card = login.create_card(&NewCard {
        project: offer.project.clone(),
        kind,
        title: offer.title.trim().to_string(),
        description: offer.description.clone(),
        mine: true,
        statuses: Vec::new(),
    })?;
    // Not worth stopping for.
    if let Ok(moves) = login.moves(&card.key)
        && let Some(m) = moves.iter().find(|m| m.stage == Stage::Doing)
    {
        let _ = login.apply_move(&card.key, &m.id);
    }
    Ok(card.key)
}

fn cards_made(keys: &[String], cx: &App) -> String {
    let args = [
        ("count", keys.len().into()),
        ("keys", keys.join(", ").into()),
    ];
    ta(cx, "split-cards-made", args)
}

impl RepoView {
    /// The plan is what the middle shows.
    pub(super) fn previewing(&self) -> bool {
        self.preview.is_some() && self.panel_open && self.right == Right::Split
    }

    /// A plan arrived: made at once where the person chose so, except into
    /// the main branch or with cards to make in Jira, or shown.
    pub(super) fn plan_arrived(&mut self, plan: Plan, w: &mut Window, cx: &mut Context<Self>) {
        let alone = settings(cx).commit_ai_auto
            && !plan.writes_main()
            && plan.new_cards() == 0
            && plan.wrong().is_none();
        self.split_panel.update(cx, |p, cx| p.show(plan, w, cx));
        self.draw_plan(cx);
        if alone {
            return self.apply_plan(w, cx);
        }
        self.show_plan(w, cx);
    }

    pub(super) fn show_plan(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let same = self.split_panel.read(cx).plan().at.same_files(&self.work);
        if self.preview.is_none() || !same {
            self.drop_plan(cx);
            return notify_info(w, t(cx, "split-moved"), cx);
        }
        if self.diff_big {
            self.set_big(false, cx);
        }
        self.table = None;
        self.right = Right::Split;
        self.panel_open = true;
        self.split_scroll = UniformListScrollHandle::new();
        cx.notify();
    }

    /// Draws the plan again, over the repository as it is.
    pub(super) fn draw_plan(&mut self, cx: &mut Context<Self>) {
        let Some(loaded) = &self.loaded else { return };
        let options = Options {
            show_all: true,
            colors: settings(cx).colors_of(&self.path),
        };
        let dark = cx.theme().is_dark();
        let (preview, colors) = {
            let plan = self.split_panel.read(cx).plan();
            let (snap, new) = plan.preview(&loaded.snap, now());
            let graph = Graph::new(&snap, &options);
            let color = |name: &Option<String>| {
                let name = name.as_deref().unwrap_or(&plan.at.branch);
                slot_color(graph.slot(Some(name)), dark)
            };
            let colors = plan.branches.iter().map(|b| color(&b.name)).collect();
            (Preview { snap, graph, new }, colors)
        };
        self.preview = Some(Rc::new(preview));
        self.split_panel.update(cx, |p, _| p.colors = colors);
        cx.notify();
    }

    fn drop_plan(&mut self, cx: &mut Context<Self>) {
        self.preview = None;
        self.changes_panel.update(cx, |p, cx| p.plan_gone(cx));
        cx.notify();
    }

    pub(super) fn on_split_event(
        &mut self,
        event: &SplitEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            SplitEvent::Changed if self.preview.is_some() => self.draw_plan(cx),
            SplitEvent::Changed => {}
            // It waits behind the button that asked for it.
            SplitEvent::Close => self.right = Right::Changes,
            SplitEvent::Discard => {
                self.drop_plan(cx);
                self.right = Right::Changes;
            }
            SplitEvent::Apply => self.apply_plan(w, cx),
        }
        cx.notify();
    }

    fn apply_plan(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        // An edit not saved yet would be left out.
        if let Some(file) = self.unsaved(cx) {
            let args = [("file", file.into())];
            self.show_plan(w, cx);
            return notify_info(w, ta(cx, "split-unsaved", args), cx);
        }
        let plan = self.split_panel.update(cx, |p, cx| {
            p.busy = true;
            cx.notify();
            p.plan().clone()
        });
        let path = self.path.clone();
        let login = self.jira(cx);
        let work = cx.background_executor().spawn(async move {
            plan.apply(&path, |offer| {
                let login = login.as_ref().ok_or("Jira?")?;
                make_card(login, offer).map_err(|e| e.to_string())
            })
        });
        cx.spawn_in(w, async move |this, cx| {
            let result = work.await;
            this.update_in(cx, |this, w, cx| {
                this.split_panel.update(cx, |p, _| p.busy = false);
                this.drop_plan(cx);
                if this.right == Right::Split {
                    this.right = Right::Changes;
                    this.panel_open = result.is_err();
                }
                match result {
                    Ok(done) => {
                        let args = [
                            ("branches", done.branches.into()),
                            ("commits", done.commits.into()),
                            ("on", done.on.into()),
                        ];
                        let mut text = ta(cx, "split-done", args);
                        if !done.cards.is_empty() {
                            text = format!("{text} {}", cards_made(&done.cards, cx));
                            this.load_tasks(cx);
                        }
                        notify_ok(w, text, cx);
                    }
                    Err(Stopped::Moved) => notify_info(w, t(cx, "split-moved"), cx),
                    Err(Stopped::Card { error, cards }) => {
                        let mut text = format!("{}\n{error}", t(cx, "split-card-failed"));
                        if !cards.is_empty() {
                            text = format!("{text}\n{}", cards_made(&cards, cx));
                            this.load_tasks(cx);
                        }
                        notify_info(w, text, cx);
                    }
                    Err(Stopped::Failed {
                        error,
                        commits,
                        cards,
                    }) => {
                        if !cards.is_empty() {
                            notify_info(w, cards_made(&cards, cx), cx);
                            this.load_tasks(cx);
                        }
                        this.plan_failed(&error, commits, w, cx)
                    }
                }
                this.reload(cx);
            })
            .ok();
        })
        .detach();
    }

    fn plan_failed(&self, error: &Error, commits: usize, w: &mut Window, cx: &mut Context<Self>) {
        let title = ta(cx, "split-failed", [("count", commits.into())]);
        show_error(w, title, error, cx);
    }

    pub(super) fn on_changes_event(
        &mut self,
        event: &ChangesEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            ChangesEvent::Changed { full: true } => self.reload(cx),
            ChangesEvent::Changed { full: false } => self.refresh_changes(cx),
            ChangesEvent::Close => self.close_panel(cx),
            ChangesEvent::History(path) => self.show_history(path.clone(), cx),
            ChangesEvent::Plan(plan) => self.plan_arrived((**plan).clone(), w, cx),
            ChangesEvent::ShowPlan => self.show_plan(w, cx),
        }
    }

    pub(super) fn render_preview(&self, cx: &mut Context<Self>) -> Option<Div> {
        let preview = self.preview.clone().filter(|_| self.previewing())?;
        let theme = cx.theme();
        let (border, primary, muted_fg) = (theme.border, theme.primary, theme.muted_foreground);
        let strip = h_flex()
            .flex_none()
            .px_4()
            .py_2()
            .gap_2()
            .border_b_1()
            .border_color(border)
            .child(Icon::new(crate::icons::SUGGEST).small().text_color(primary))
            .child(
                div()
                    .flex_none()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(t(cx, "split-preview")),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_xs()
                    .text_color(muted_fg)
                    .child(t(cx, "split-preview-about")),
            );
        let count = preview.graph.rows.len();
        let list = uniform_list(
            "split-graph",
            count,
            cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                range
                    .map(|i| this.preview_row(&preview, i, cx))
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.split_scroll)
        .size_full()
        .pb_2();
        Some(
            v_flex().size_full().child(strip).child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(list)
                    .smooth_scrollbar(&self.split_scroll),
            ),
        )
    }

    /// A row of the drawn plan. There is nothing to do on it: half of what
    /// it shows does not exist.
    fn preview_row(&self, p: &Preview, i: usize, cx: &App) -> AnyElement {
        let theme = cx.theme();
        let dark = theme.is_dark();
        let (bg, fg, muted_fg, primary) = (
            theme.background,
            theme.foreground,
            theme.muted_foreground,
            theme.primary,
        );
        let c = p.graph.commit_of[i];
        let commit = &p.snap.commits[c as usize];
        let new = (c as usize) < p.new;
        let refs = p.graph.refs_at.get(&c).into_iter().flatten();
        let mut names: Vec<(&str, Hsla)> = Vec::new();
        for r in refs.map(|&r| &p.snap.refs[r as usize]) {
            let name = branch_of(r).unwrap_or(&r.name);
            if r.kind != RefKind::Tag && !names.iter().any(|(n, _)| *n == name) {
                names.push((name, slot_color(p.graph.slot(Some(name)), dark)));
            }
        }
        let more = names.len().saturating_sub(1);
        let first = names.first().copied();
        let label = h_flex()
            .flex_none()
            .w(px(self.labels_width(cx).min(150.0)))
            .h_full()
            .pl_2()
            .gap_1()
            .when_some(first, |d, (name, color)| {
                d.child(
                    div()
                        .min_w_0()
                        .truncate()
                        .px_1p5()
                        .rounded_md()
                        .border_1()
                        .border_color(color)
                        .bg(color.opacity(if new { 0.3 } else { 0.1 }))
                        .text_xs()
                        .text_color(if new { fg } else { muted_fg })
                        .child(name.to_string()),
                )
                .when(more > 0, |d| {
                    d.child(
                        div()
                            .flex_none()
                            .text_xs()
                            .text_color(muted_fg)
                            .child(format!("+{more}")),
                    )
                })
                .child(
                    div()
                        .flex_1()
                        .min_w(px(4.0))
                        .h(px(1.5))
                        .bg(color.opacity(0.55)),
                )
            });
        let paint = CommitPaint {
            row: p.graph.rows[i].clone(),
            head: p.snap.summary.head.as_deref() == Some(commit.id.as_str()),
            merge: commit.parents.len() > 1,
            connector: first.map(|(_, color)| color.opacity(0.55)),
            wip: None,
            // The new ones are plain dots.
            author: (!new).then(|| graph_paint::Author {
                picture: self
                    .avatars
                    .get(&commit.email.trim().to_lowercase())
                    .cloned(),
                name: commit.author.clone().into(),
                initials: initials(&commit.author).into(),
                color: author_color(&commit.author, dark),
            }),
        };
        let width = graph_width(p.graph.lanes_used);
        let cell = graph_paint::commit_cell(i, paint, width, dark, bg);
        let end = if new {
            div()
                .flex_none()
                .px_1p5()
                .rounded_md()
                .bg(primary.opacity(0.15))
                .text_xs()
                .child(t(cx, "split-new"))
        } else {
            div()
                .flex_none()
                .text_xs()
                .text_color(muted_fg)
                .child(i18n(cx).ago(commit.time))
        };
        h_flex()
            .w_full()
            .h(px(ROW_HEIGHT))
            .pr_3()
            .gap_2()
            .overflow_hidden()
            .text_sm()
            .child(h_flex().flex_none().h_full().child(label).child(cell))
            .child(
                div()
                    .flex_1()
                    // The title before what follows it.
                    .min_w(px(140.0))
                    .truncate()
                    .text_color(if new { fg } else { muted_fg })
                    .when(new, |d| d.font_weight(FontWeight::MEDIUM))
                    .child(commit.subject.clone()),
            )
            .child(end)
            .into_any_element()
    }
}
