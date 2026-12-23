//! The conversation of a pull request (its description, comments and
//! reviews, with the box to add one) and the list of its checks.

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Textarea;
use gpui_kit::component::text::TextView;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, IconName, Sizable as _, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use rumbo_core::forge::{
    Action, CheckResult, Kind, PrDetail, PrState, Talk, TalkKind, can_request_changes, strip_images,
};

use super::{PrEvent, PrPanel, chip};
use crate::state::{i18n, t, ta};

/// The runs with checks that failed or were cancelled.
pub(super) fn to_rerun(detail: &PrDetail) -> Vec<u64> {
    let bad = |r: CheckResult| matches!(r, CheckResult::Failed | CheckResult::Cancelled);
    let checks = detail.checks.iter().filter(|c| bad(c.result));
    let mut runs: Vec<u64> = checks.filter_map(|c| c.run).collect();
    runs.sort_unstable();
    runs.dedup();
    runs
}

impl PrPanel {
    /// Sends what is written as a comment or a review.
    fn say(&mut self, make: fn(String) -> Action, cx: &mut Context<Self>) {
        let text = self.comment.read(cx).value().trim().to_string();
        cx.emit(PrEvent::Act(make(text)));
    }

    /// What was written got there: the box is free again.
    pub fn said(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.comment.update(cx, |s, cx| s.set_value("", window, cx));
    }

    pub(super) fn render_talk(&self, detail: &PrDetail, cx: &mut Context<Self>) -> AnyElement {
        let border = cx.theme().border;
        let muted_fg = cx.theme().muted_foreground;
        let body = strip_images(detail.body.trim());
        let description = if body.is_empty() {
            div()
                .text_sm()
                .text_color(muted_fg)
                .child(t(cx, "pr-no-description"))
                .into_any_element()
        } else {
            TextView::markdown(("pr-body", detail.pr.number as usize), body)
                .selectable(true)
                .text_sm()
                .into_any_element()
        };
        let talk = detail.talk.iter().enumerate();
        let talk: Vec<_> = talk.map(|(i, c)| self.render_said(i, c, cx)).collect();
        let list = v_flex()
            .px_4()
            .py_3()
            .gap_3()
            .child(description)
            .children(talk);
        v_flex()
            .flex_1()
            .min_h_0()
            .child(self.scrolled("pr-talk", list, cx))
            .child(
                div()
                    .flex_none()
                    .border_t_1()
                    .border_color(border)
                    .child(self.render_box(detail, cx)),
            )
            .into_any_element()
    }

    fn render_said(&self, i: usize, c: &Talk, cx: &App) -> AnyElement {
        let theme = cx.theme();
        let (muted_fg, border) = (theme.muted_foreground, theme.border);
        let mono = theme.mono_font_family.clone();
        let look = match &c.kind {
            TalkKind::Approved => Some((theme.success, IconName::Check, "pr-said-approved")),
            TalkKind::ChangesRequested => {
                Some((theme.danger, IconName::TriangleAlert, "pr-said-changes"))
            }
            TalkKind::Reviewed => Some((muted_fg, IconName::Eye, "pr-said-reviewed")),
            TalkKind::Comment | TalkKind::Line { .. } => None,
        };
        let place = match &c.kind {
            TalkKind::Line {
                path,
                line: Some(line),
            } => Some(format!("{path}:{line}")),
            TalkKind::Line { path, line: None } => Some(path.clone()),
            _ => None,
        };
        let body = strip_images(c.body.trim());
        v_flex()
            .rounded_md()
            .border_1()
            .border_color(border)
            .child(
                h_flex()
                    .px_3()
                    .py_1p5()
                    .gap_2()
                    .flex_wrap()
                    .bg(theme.muted.opacity(0.4))
                    .text_xs()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(c.author.clone()),
                    )
                    .child(div().text_color(muted_fg).child(i18n(cx).ago(c.time)))
                    .when_some(look, |d, (color, icon, id)| {
                        d.child(chip(color, Some(icon), t(cx, id)))
                    }),
            )
            .when_some(place, |d, place| {
                d.child(
                    div()
                        .px_3()
                        .pt_2()
                        .text_xs()
                        .font_family(mono)
                        .text_color(muted_fg)
                        .child(place),
                )
            })
            .when(!body.is_empty(), |d| {
                d.child(
                    div().px_3().py_2().child(
                        TextView::markdown(("pr-said", i), body)
                            .selectable(true)
                            .text_sm(),
                    ),
                )
            })
            .into_any_element()
    }

    /// The box to comment and, on open ones, to approve or ask for changes.
    fn render_box(&self, detail: &PrDetail, cx: &mut Context<Self>) -> Div {
        let muted_fg = cx.theme().muted_foreground;
        let kind = self.forge.as_ref().map_or(Kind::GitHub, |f| f.kind);
        let login = self.forge.as_ref().and_then(|f| f.login.clone());
        // GitHub refuses reviews of one's own.
        let own = kind == Kind::GitHub && login.is_some_and(|l| l == detail.pr.author);
        let empty = self.comment.read(cx).value().trim().is_empty();
        let open = detail.pr.state == PrState::Open;
        v_flex()
            .px_4()
            .py_3()
            .gap_2()
            .child(Textarea::new(&self.comment))
            .child(
                h_flex()
                    .gap_2()
                    .flex_wrap()
                    .justify_end()
                    .when(own && open, |d| {
                        d.child(
                            div()
                                .flex_1()
                                .min_w(px(120.0))
                                .text_xs()
                                .text_color(muted_fg)
                                .child(t(cx, "pr-own")),
                        )
                    })
                    .child(
                        Button::new("pr-comment")
                            .small()
                            .outline()
                            .label(t(cx, "pr-comment"))
                            .disabled(self.busy || empty)
                            .on_click(cx.listener(|this, _, _, cx| this.say(Action::Comment, cx))),
                    )
                    .when(open && !own && can_request_changes(kind), |d| {
                        d.child(
                            Button::new("pr-ask-changes")
                                .small()
                                .outline()
                                .label(t(cx, "pr-ask-changes"))
                                .tooltip(t(cx, "pr-ask-changes-tip"))
                                .disabled(self.busy || empty)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.say(Action::RequestChanges, cx)
                                })),
                        )
                    })
                    .when(open && !own, |d| {
                        d.child(
                            Button::new("pr-approve")
                                .small()
                                .primary()
                                .icon(IconName::Check)
                                .label(t(cx, "pr-approve"))
                                .disabled(self.busy)
                                .on_click(
                                    cx.listener(|this, _, _, cx| this.say(Action::Approve, cx)),
                                ),
                        )
                    }),
            )
    }

    pub(super) fn render_checks(&self, detail: &PrDetail, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let (muted_fg, hover) = (theme.muted_foreground, theme.list_hover);
        let mut checks = detail.checks.clone();
        // What needs a look first.
        checks.sort_by_key(|c| match c.result {
            CheckResult::Failed => 0,
            CheckResult::Cancelled => 1,
            CheckResult::Running => 2,
            CheckResult::Passed => 3,
            CheckResult::Skipped => 4,
        });
        let again = to_rerun(detail);
        let rows: Vec<_> = checks
            .into_iter()
            .enumerate()
            .map(|(i, c)| {
                let (color, icon, id) = match c.result {
                    CheckResult::Passed => (theme.success, IconName::CircleCheck, "pr-check-ok"),
                    CheckResult::Failed => (theme.danger, IconName::CircleX, "pr-check-failed"),
                    CheckResult::Cancelled => {
                        (theme.warning, IconName::TriangleAlert, "pr-check-cancelled")
                    }
                    CheckResult::Skipped => (muted_fg, IconName::Minus, "pr-check-skipped"),
                    CheckResult::Running => (theme.warning, IconName::Loader, "pr-check-running"),
                };
                let name = match c.group.is_empty() {
                    true => c.name,
                    false => format!("{} · {}", c.group, c.name),
                };
                h_flex()
                    .id(("pr-check", i))
                    .px_4()
                    .h(px(30.0))
                    .gap_2()
                    .text_sm()
                    .hover(move |s| s.bg(hover))
                    .child(Icon::new(icon).small().text_color(color))
                    .child(div().flex_1().min_w_0().truncate().child(name))
                    .child(
                        div()
                            .flex_none()
                            .text_xs()
                            .text_color(color)
                            .child(t(cx, id)),
                    )
                    .when(!c.url.is_empty(), |d| {
                        d.child(
                            Button::new(("pr-check-open", i))
                                .ghost()
                                .xsmall()
                                .icon(IconName::ExternalLink)
                                .tooltip(t(cx, "pr-open-browser"))
                                .on_click(move |_, _, cx| cx.open_url(&c.url)),
                        )
                    })
            })
            .collect();
        let none = rows.is_empty();
        let count = again.len();
        let list = v_flex()
            .py_2()
            .when(none, |d| {
                d.child(
                    div()
                        .px_4()
                        .text_sm()
                        .text_color(muted_fg)
                        .child(t(cx, "pr-no-checks")),
                )
            })
            .when(!again.is_empty(), |d| {
                d.child(
                    h_flex().px_4().pb_2().child(
                        Button::new("pr-rerun")
                            .small()
                            .outline()
                            .icon(Icon::new(crate::icons::RELOAD))
                            .label(ta(cx, "pr-rerun", [("count", count.into())]))
                            .disabled(self.busy)
                            .on_click(cx.listener(move |_, _, _, cx| {
                                cx.emit(PrEvent::Rerun(again.clone()))
                            })),
                    ),
                )
            })
            .children(rows);
        self.scrolled("pr-checks", list, cx)
    }
}
