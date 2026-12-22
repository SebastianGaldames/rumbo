//! Rewriting the current branch from a commit's context menu: moving the
//! branch to that commit (reset) and joining that commit and the ones after
//! it into one (squash).

use gpui_kit::component::input::{Textarea, TextareaState};
use gpui_kit::component::{ActiveTheme as _, WindowExt as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use rumbo_core::rewrite::{self, ResetMode, SquashPlan, SquashProblem};

use super::RepoView;
use crate::ops::{confirm, notify_info, notify_ok, show_error, spawn_op};
use crate::state::{t, ta};

impl RepoView {
    /// Moves the current branch to `id`: soft and mixed right away, like
    /// any other menu choice; hard after a confirmation, since it throws
    /// work away. Commits already on a remote are pointed out first.
    pub(super) fn reset_with(
        &mut self,
        id: String,
        mode: ResetMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let repo = self.path.clone();
        let target = id.clone();
        spawn_op(
            window,
            cx,
            move || rewrite::reset_plan(&repo, &target),
            move |this, plan, window, cx| {
                let plan = match plan {
                    Ok(p) => p,
                    Err(e) => return show_error(window, t(cx, "error-title-reset"), &e, cx),
                };
                if plan.dropped == 0 && plan.gained == 0 && mode != ResetMode::Hard {
                    return notify_info(window, t(cx, "reset-already-here"), cx);
                }
                let warn = (plan.published > 0)
                    .then(|| ta(cx, "rewrite-published", [("count", plan.published.into())]));
                if mode != ResetMode::Hard && warn.is_none() {
                    return this.run_reset(id, mode, window, cx);
                }
                let mut body = if mode == ResetMode::Hard {
                    t(cx, "reset-hard-body")
                } else {
                    String::new()
                };
                if let Some(w) = warn {
                    if !body.is_empty() {
                        body.push_str("\n\n");
                    }
                    body.push_str(&w);
                }
                let (title, ok, danger) = match mode {
                    ResetMode::Hard => (t(cx, "reset-hard-title"), t(cx, "reset-hard"), true),
                    _ => (t(cx, "reset-confirm-title"), t(cx, "reset-confirm"), false),
                };
                let weak = cx.entity().downgrade();
                confirm(window, title, body, ok, danger, cx, move |window, cx| {
                    let id = id.clone();
                    weak.update(cx, |this, cx| this.run_reset(id, mode, window, cx))
                        .ok();
                });
            },
        );
    }

    fn run_reset(
        &mut self,
        id: String,
        mode: ResetMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let repo = self.path.clone();
        let target = id.clone();
        spawn_op(
            window,
            cx,
            move || rewrite::reset(&repo, &target, mode),
            move |this, result, window, cx| {
                match result {
                    Ok(()) => notify_ok(
                        window,
                        ta(
                            cx,
                            "reset-done",
                            [("commit", this.commit_label(&id).into())],
                        ),
                        cx,
                    ),
                    Err(e) => show_error(window, t(cx, "error-title-reset"), &e, cx),
                }
                this.reload(cx);
            },
        );
    }

    /// Joins the commits marked with Ctrl or Shift + click into one, after
    /// the person checks the new message. They must be in a row.
    pub(super) fn squash_marked(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(loaded) = self.loaded.clone() else {
            return;
        };
        // History is listed newest first: the last marked one in that order
        // is the oldest.
        let mut at: Vec<usize> = self
            .marked
            .iter()
            .filter_map(|id| loaded.snap.commits.iter().position(|c| c.id == *id))
            .collect();
        at.sort_unstable();
        let (Some(&first), Some(&last)) = (at.first(), at.last()) else {
            return;
        };
        let newest = loaded.snap.commits[first].id.clone();
        let oldest = loaded.snap.commits[last].id.clone();
        let wanted = at.len();
        let repo = self.path.clone();
        let (o, n) = (oldest.clone(), newest.clone());
        cx.spawn_in(window, async move |this, cx| {
            let plan = cx
                .background_executor()
                .spawn(async move { rewrite::squash_plan(&repo, &o, &n) })
                .await;
            this.update_in(cx, |this, window, cx| match plan {
                // Marked ones with others in between are not "in a row".
                Ok(plan) if plan.commits.len() != wanted => {
                    notify_info(window, t(cx, "squash-not-in-a-row"), cx)
                }
                Ok(plan) => this.squash_form(oldest, newest, plan, window, cx),
                Err(problem) => this.squash_problem(problem, window, cx),
            })
            .ok();
        })
        .detach();
    }

    fn squash_problem(
        &mut self,
        problem: SquashProblem,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = match problem {
            SquashProblem::NotOnBranch => "squash-not-on-branch",
            SquashProblem::OnlyOne => "squash-only-one",
            SquashProblem::First => "squash-first",
            SquashProblem::Merges => "squash-merges",
            SquashProblem::Staged => "squash-staged",
            SquashProblem::Git(e) => {
                return show_error(window, t(cx, "error-title-squash"), &e, cx);
            }
        };
        notify_info(window, t(cx, id), cx);
    }

    fn squash_form(
        &mut self,
        oldest: String,
        newest: String,
        plan: SquashPlan,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let message = cx.new(|cx| {
            let mut state = TextareaState::new(window, cx).auto_grow(4, 12);
            state.set_value(plan.message(), window, cx);
            state
        });
        let branch = self.current_branch().unwrap_or_else(|| t(cx, "detached"));
        let intro = ta(
            cx,
            "squash-body",
            [
                ("count", plan.commits.len().into()),
                ("branch", branch.into()),
            ],
        );
        let warning = (plan.published > 0)
            .then(|| ta(cx, "rewrite-published", [("count", plan.published.into())]));
        let (title, ok, cancel, label) = (
            ta(cx, "squash-title", [("count", plan.commits.len().into())]),
            t(cx, "squash-ok"),
            t(cx, "cancel"),
            ta(cx, "squash-message", [("count", plan.commits.len().into())]),
        );
        let weak = cx.entity().downgrade();
        window.open_alert_dialog(cx, move |alert, window, cx| {
            let muted = cx.theme().muted_foreground;
            let warn = cx.theme().warning;
            let (weak, message) = (weak.clone(), message.clone());
            let (oldest, newest) = (oldest.clone(), newest.clone());
            let focus = message.clone();
            focus.update(cx, |s, cx| s.focus(window, cx));
            alert
                .width(px(560.0))
                .title(SharedString::from(title.clone()))
                .child(
                    v_flex()
                        .gap_2()
                        .child(div().text_sm().text_color(muted).child(intro.clone()))
                        .when_some(warning.clone(), |d, w| {
                            d.child(
                                div()
                                    .p_2()
                                    .rounded_md()
                                    .bg(warn.opacity(0.12))
                                    .text_xs()
                                    .child(w),
                            )
                        })
                        .child(div().text_xs().text_color(muted).child(label.clone()))
                        .child(Textarea::new(&message)),
                )
                .confirm()
                .ok_text(ok.clone())
                .cancel_text(cancel.clone())
                .on_ok(move |_, window, cx| {
                    let text = message.read(cx).value().trim().to_string();
                    if text.is_empty() {
                        return false;
                    }
                    let (oldest, newest) = (oldest.clone(), newest.clone());
                    weak.update(cx, |this, cx| {
                        this.run_squash(oldest, newest, text, window, cx)
                    })
                    .ok();
                    true
                })
        });
    }

    fn run_squash(
        &mut self,
        oldest: String,
        newest: String,
        message: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let repo = self.path.clone();
        spawn_op(
            window,
            cx,
            move || {
                rewrite::squash(&repo, &oldest, &newest, &message).map_err(|p| match p {
                    SquashProblem::Git(e) => e,
                    other => rumbo_core::Error::Git(format!("{other:?}")),
                })
            },
            move |this, result, window, cx| {
                match result {
                    Ok(_) => {
                        this.marked.clear();
                        this.mark_anchor = None;
                        notify_ok(window, t(cx, "squash-done"), cx)
                    }
                    Err(e) => show_error(window, t(cx, "error-title-squash"), &e, cx),
                }
                this.reload(cx);
            },
        );
    }
}
