//! What the pull request panel asks the repository view to do: comments
//! and reviews, merging (with its dialog), closing, editing, running checks
//! again and deleting the branch.

use std::rc::Rc;

use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputState, Textarea, TextareaState};
use gpui_kit::component::radio::{Radio, RadioGroup};
use gpui_kit::component::{ActiveTheme as _, Sizable as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use rumbo_core::forge::{
    self, Action, Checks, Cleaned, Forge, ForgeError, Local, MergeMethod, MergeOptions, MergeState,
    NotDeleted, PrDetail, PrState,
};

use super::RepoView;
use crate::ops::{confirm, notify_info, notify_ok, show_error};
use crate::pr_text::show_forge_error;
use crate::state::{settings, t, ta, update_settings};

/// `#41, #43`
fn numbers(list: &[u64]) -> String {
    let all: Vec<String> = list.iter().map(|n| format!("#{n}")).collect();
    all.join(", ")
}

impl RepoView {
    /// Runs `work` for the shown pull request; `done` gets its result with
    /// the view free again and everything being read anew.
    fn pr_work<T: Send + 'static>(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        work: impl FnOnce(&Forge, &std::path::Path) -> T + Send + 'static,
        done: impl FnOnce(&mut Self, T, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let Some(forge) = self.prs.forge.clone() else {
            return;
        };
        if self.is_busy() {
            return;
        }
        drop(self.start_busy("busy-pr", cx));
        self.set_pr_busy(true, cx);
        let repo = self.path.clone();
        cx.spawn_in(window, async move |this, cx| {
            let work = async move { work(&forge, &repo) };
            let result = cx.background_executor().spawn(work).await;
            this.update_in(cx, |this, window, cx| {
                this.end_busy(cx);
                this.set_pr_busy(false, cx);
                this.pr_panel.update(cx, |p, cx| p.refresh(cx));
                this.read_prs(cx);
                done(this, result, window, cx);
            })
            .ok();
        })
        .detach();
    }

    fn set_pr_busy(&mut self, busy: bool, cx: &mut Context<Self>) {
        self.pr_panel.update(cx, |p, cx| {
            p.busy = busy;
            cx.notify();
        });
    }

    /// Does an action, asking first when it closes the pull request.
    pub(super) fn act_on_pr(
        &mut self,
        action: Action,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(number) = self.pr_panel.read(cx).number() else {
            return;
        };
        if action != Action::Close {
            return self.run_pr_action(number, action, window, cx);
        }
        let weak = cx.entity().downgrade();
        confirm(
            window,
            ta(cx, "pr-close-title", [("number", number.into())]),
            t(cx, "pr-close-body"),
            t(cx, "pr-close"),
            true,
            cx,
            move |window, cx| {
                weak.update(cx, |this, cx| {
                    this.run_pr_action(number, Action::Close, window, cx)
                })
                .ok();
            },
        );
    }

    fn run_pr_action(
        &mut self,
        number: u64,
        action: Action,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let done_id = match &action {
            Action::Comment(_) => "pr-done-comment",
            Action::Approve(_) => "pr-done-approve",
            Action::RequestChanges(_) => "pr-done-changes",
            Action::Close => "pr-done-close",
            Action::Reopen => "pr-done-reopen",
            Action::Ready => "pr-done-ready",
            Action::Draft => "pr-done-draft",
            Action::Edit { .. } | Action::Retarget(_) | Action::Merge { .. } => "pr-done-edit",
        };
        let said = matches!(
            action,
            Action::Comment(_) | Action::Approve(_) | Action::RequestChanges(_)
        );
        self.pr_work(
            window,
            cx,
            move |forge, repo| forge::act(forge, repo, number, &action),
            move |this, result, window, cx| match result {
                Ok(()) => {
                    if said {
                        this.pr_panel.update(cx, |p, cx| p.said(window, cx));
                    }
                    notify_ok(window, ta(cx, done_id, [("number", number.into())]), cx);
                }
                Err(e) => Self::pr_failed(number, &e, window, cx),
            },
        );
    }

    fn pr_failed(number: u64, e: &ForgeError, window: &mut Window, cx: &mut App) {
        let title = ta(cx, "pr-action-failed", [("number", number.into())]);
        show_forge_error(window, title, e, cx);
    }

    pub(super) fn rerun_checks(
        &mut self,
        runs: Vec<u64>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(number) = self.pr_panel.read(cx).number() else {
            return;
        };
        self.pr_work(
            window,
            cx,
            move |forge, repo| {
                forge::rerun_failed(forge, repo, &runs)?;
                // GitHub takes a moment to show them running.
                std::thread::sleep(std::time::Duration::from_secs(3));
                Ok(())
            },
            move |_, result, window, cx| match result {
                Ok(()) => notify_ok(window, t(cx, "pr-done-rerun"), cx),
                Err(e) => Self::pr_failed(number, &e, window, cx),
            },
        );
    }

    /// The dialog to change the title and the description.
    pub(super) fn edit_pr(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(detail) = self.pr_panel.read(cx).detail() else {
            return;
        };
        let number = detail.pr.number;
        let title = cx.new(|cx| {
            let mut s = InputState::new(window, cx);
            s.set_value(detail.pr.title.clone(), window, cx);
            s
        });
        let body = cx.new(|cx| {
            let mut s = TextareaState::new(window, cx)
                .auto_grow(8, 18)
                .placeholder(t(cx, "pr-form-body-placeholder"));
            s.set_value(detail.body.clone(), window, cx);
            s
        });
        let weak = cx.entity().downgrade();
        let heading = ta(cx, "pr-edit-title", [("number", number.into())]);
        let (ok, cancel) = (t(cx, "pr-edit-save"), t(cx, "cancel"));
        crate::glass::open_alert(window, cx, move |alert, _, _| {
            let (weak, t1, b1) = (weak.clone(), title.clone(), body.clone());
            alert
                .width(px(600.0))
                .title(SharedString::from(heading.clone()))
                .child(
                    v_flex()
                        .gap_3()
                        .pt_1()
                        .child(Input::new(&title))
                        .child(Textarea::new(&body)),
                )
                .confirm()
                .ok_text(ok.clone())
                .cancel_text(cancel.clone())
                .on_ok(move |_, window, cx| {
                    let title = t1.read(cx).value().trim().to_string();
                    if title.is_empty() {
                        return false;
                    }
                    let body = b1.read(cx).value().trim().to_string();
                    let action = Action::Edit { title, body };
                    weak.update(cx, |this, cx| {
                        this.run_pr_action(number, action, window, cx)
                    })
                    .ok();
                    true
                })
        });
    }

    /// The dialog to merge the shown pull request.
    pub(super) fn merge_pr(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(detail), Some(forge)) = (self.pr_panel.read(cx).detail(), self.prs.forge.clone())
        else {
            return;
        };
        let title = ta(cx, "pr-merge-title", [("number", detail.pr.number.into())]);
        let (ok, cancel) = (t(cx, "pr-merge"), t(cx, "cancel"));
        let form = MergeForm::new(detail.clone(), forge, self.path.clone(), cx);
        let weak = cx.entity().downgrade();
        crate::glass::open_alert(window, cx, move |alert, _, _| {
            let (form_ok, weak, detail) = (form.clone(), weak.clone(), detail.clone());
            alert
                .width(px(520.0))
                .title(SharedString::from(title.clone()))
                .child(form.clone())
                .confirm()
                .ok_text(ok.clone())
                .cancel_text(cancel.clone())
                .on_ok(move |_, window, cx| {
                    let Some((method, delete)) = form_ok.read(cx).answer() else {
                        return false;
                    };
                    update_settings(cx, |s| s.pr_keep_branch = !delete);
                    let detail = detail.clone();
                    weak.update(cx, |this, cx| {
                        this.run_pr_merge(detail, method, delete, window, cx)
                    })
                    .ok();
                    true
                })
        });
    }

    fn run_pr_merge(
        &mut self,
        detail: Rc<PrDetail>,
        method: MergeMethod,
        delete: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let logins = settings(cx).github_accounts.clone();
        let detail = (*detail).clone();
        let (number, base) = (detail.pr.number, detail.pr.base.clone());
        let work = move |forge: &Forge, repo: &std::path::Path| {
            let action = Action::Merge {
                method,
                head: detail.head_oid.clone(),
            };
            forge::act(forge, repo, number, &action)?;
            // A queue may merge it later: then the branch stays.
            let merged = forge::is_merged(forge, repo, number).unwrap_or(false);
            let cleaned = (merged && delete)
                .then(|| forge::delete_branch(forge, repo, &logins, &detail, true));
            Ok::<_, ForgeError>((merged, cleaned))
        };
        self.pr_work(window, cx, work, move |this, result, window, cx| {
            let (merged, cleaned) = match result {
                Ok(r) => r,
                Err(e) => return Self::pr_failed(number, &e, window, cx),
            };
            let id = if merged { "pr-merged" } else { "pr-queued" };
            let args = [("number", number.into()), ("base", base.into())];
            notify_ok(window, ta(cx, id, args), cx);
            if let Some(cleaned) = cleaned {
                Self::tell_cleaned(cleaned, window, cx);
            }
            // The merge is only on the remote until it is fetched.
            this.reload(cx);
            this.fetch(window, cx);
        });
    }

    /// Deletes the branch of a merged or closed pull request, after asking.
    pub(super) fn delete_pr_branch(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(detail) = self.pr_panel.read(cx).detail() else {
            return;
        };
        let merged = detail.pr.state == PrState::Merged;
        let branch = detail.pr.head.clone();
        let body = match merged {
            true => "pr-delete-branch-body",
            false => "pr-delete-branch-unmerged",
        };
        let weak = cx.entity().downgrade();
        confirm(
            window,
            ta(cx, "pr-delete-branch-title", [("branch", branch.into())]),
            t(cx, body),
            t(cx, "pr-delete-branch"),
            true,
            cx,
            move |window, cx| {
                let detail = (*detail).clone();
                weak.update(cx, |this, cx| {
                    let logins = settings(cx).github_accounts.clone();
                    this.pr_work(
                        window,
                        cx,
                        move |forge, repo| {
                            forge::delete_branch(forge, repo, &logins, &detail, merged)
                        },
                        |this, cleaned, window, cx| {
                            Self::tell_cleaned(cleaned, window, cx);
                            this.reload(cx);
                        },
                    );
                })
                .ok();
            },
        );
    }

    fn tell_cleaned(cleaned: Result<Cleaned, NotDeleted>, window: &mut Window, cx: &mut App) {
        let title = t(cx, "pr-branch-not-deleted");
        match cleaned {
            Ok(c) => {
                let id = match c.local {
                    Local::Kept => "pr-branch-deleted-remote",
                    Local::None | Local::Deleted => "pr-branch-deleted",
                };
                notify_ok(window, t(cx, id), cx);
                if !c.moved.is_empty() {
                    let list = numbers(&c.moved);
                    notify_info(window, ta(cx, "pr-moved", [("list", list.into())]), cx);
                }
            }
            Err(NotDeleted::NotOurs) => notify_info(window, t(cx, "pr-branch-not-ours"), cx),
            Err(NotDeleted::Moved) => notify_info(window, t(cx, "pr-branch-moved"), cx),
            Err(NotDeleted::Needed(list)) => {
                let list = numbers(&list);
                notify_info(
                    window,
                    ta(cx, "pr-branch-needed", [("list", list.into())]),
                    cx,
                )
            }
            Err(NotDeleted::Forge(e)) => show_forge_error(window, title, &e, cx),
            Err(NotDeleted::Git(text)) => {
                show_error(window, title, &rumbo_core::Error::Git(text), cx)
            }
        }
    }
}

/// What has to be asked before merging.
struct Known {
    options: MergeOptions,
    /// Open pull requests on top of this one.
    above: Vec<u64>,
    can_delete: bool,
}

struct MergeForm {
    detail: Rc<PrDetail>,
    /// `None` while it is read.
    known: Option<Known>,
    method: usize,
    delete: bool,
}

impl MergeForm {
    fn new(
        detail: Rc<PrDetail>,
        forge: Forge,
        repo: std::path::PathBuf,
        cx: &mut App,
    ) -> Entity<Self> {
        let delete = !settings(cx).pr_keep_branch;
        cx.new(|cx| {
            let d = (*detail).clone();
            let read = cx.background_executor().spawn(async move {
                let above = forge::dependents(&forge, &repo, &d.pr.head).unwrap_or_default();
                Known {
                    options: forge::merge_options(&forge, &repo),
                    above: above.iter().map(|p| p.number).collect(),
                    can_delete: forge::can_delete_branch(&repo, &forge, &d),
                }
            });
            cx.spawn(async move |this: WeakEntity<Self>, cx| {
                let known = read.await;
                this.update(cx, |this, cx| {
                    this.known = Some(known);
                    cx.notify();
                })
                .ok();
            })
            .detach();
            Self {
                detail,
                known: None,
                method: 0,
                delete,
            }
        })
    }

    /// The choice, once it can be merged.
    fn answer(&self) -> Option<(MergeMethod, bool)> {
        let known = self.known.as_ref()?;
        if self.detail.merge == MergeState::Conflicts {
            return None;
        }
        let method = *known.options.methods.get(self.method)?;
        Some((method, self.delete && known.can_delete))
    }
}

impl Render for MergeForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let (muted_fg, danger, warning) = (theme.muted_foreground, theme.danger, theme.warning);
        let pr = &self.detail.pr;
        let base = || pr.base.clone();
        let about = ta(
            cx,
            "pr-merge-about",
            [("head", pr.head.clone().into()), ("base", base().into())],
        );
        let warn = |color: Hsla, text: String| div().text_sm().text_color(color).child(text);
        let state = match self.detail.merge {
            MergeState::Conflicts => Some((danger, "pr-merge-conflicts")),
            MergeState::Blocked => Some((warning, "pr-merge-blocked")),
            MergeState::Behind => Some((warning, "pr-merge-behind")),
            MergeState::Ready | MergeState::Unknown => None,
        };
        let checks = match pr.checks {
            Checks::Failing => Some("pr-merge-checks-failing"),
            Checks::Cancelled => Some("pr-merge-checks-cancelled"),
            Checks::Pending => Some("pr-merge-checks-pending"),
            Checks::None | Checks::Passing => None,
        };
        let form = v_flex()
            .gap_3()
            .pt_1()
            .child(div().text_sm().text_color(muted_fg).child(about))
            .children(state.map(|(c, id)| warn(c, ta(cx, id, [("base", base().into())]))))
            .children(checks.map(|id| warn(warning, t(cx, id))));
        let Some(known) = &self.known else {
            return form.child(crate::skeletons::lines(3));
        };
        let methods = known.options.methods.clone();
        let several = methods.len() > 1;
        let joined = methods.get(self.method) == Some(&MergeMethod::Merge);
        let radios = methods.into_iter().enumerate().map(|(i, m)| {
            let id = match m {
                MergeMethod::Merge => "pr-merge-commit",
                MergeMethod::Squash => "pr-merge-squash",
                MergeMethod::Rebase => "pr-merge-rebase",
            };
            Radio::new(("pr-merge-method", i)).small().label(t(cx, id))
        });
        let above = numbers(&known.above);
        let stacked = !known.above.is_empty();
        form.child(
            RadioGroup::vertical("pr-merge-methods")
                .selected_index(Some(self.method))
                .disabled(!several)
                .on_click(cx.listener(|this, ix: &usize, _, cx| {
                    this.method = *ix;
                    cx.notify();
                }))
                .children(radios),
        )
        .when(known.can_delete, |d| {
            d.child(
                Checkbox::new("pr-merge-delete")
                    .small()
                    .checked(self.delete)
                    .label(ta(
                        cx,
                        "pr-merge-delete",
                        [("branch", pr.head.clone().into())],
                    ))
                    .on_click(cx.listener(|this, on: &bool, _, cx| {
                        this.delete = *on;
                        cx.notify();
                    })),
            )
        })
        .when(stacked && self.delete && known.can_delete, |d| {
            let args = [("list", above.clone().into()), ("base", base().into())];
            d.child(
                div()
                    .text_xs()
                    .text_color(muted_fg)
                    .child(ta(cx, "pr-merge-above", args)),
            )
        })
        .when(stacked && !joined, |d| {
            let args = [("list", above.clone().into())];
            d.child(warn(warning, ta(cx, "pr-merge-above-copied", args)))
        })
    }
}
