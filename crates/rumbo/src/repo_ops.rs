//! Remote and merge operations of the repository view: fetch, pull, push,
//! merge, rebase, conflicts, stash, comparing branches and file history.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui_kit::*;

use rumbo_core::merge::Outcome;
use rumbo_core::problem::{self, Problem};
use rumbo_core::stash::Stash;
use rumbo_core::sync::{PullMode, PullOutcome};
use rumbo_core::{Error, RefKind};

use super::{Busy, RepoView, Right};
use crate::conflicts::operation_key;
use crate::ops::{
    Choice, FormSpec, NameForm, choose, confirm, notify_info, notify_ok, show_error, spawn_op,
};
use crate::state::{settings, t, ta};

/// What to do after a push went through.
pub(super) type AfterPush = Box<dyn FnOnce(&mut RepoView, &mut Window, &mut Context<RepoView>)>;

impl RepoView {
    pub fn is_busy(&self) -> bool {
        self.busy.is_some()
    }

    /// What is running and git's last progress line.
    pub fn busy_status(&self) -> Option<(String, String)> {
        let busy = self.busy.as_ref()?;
        let progress = busy.progress.lock().map(|p| p.clone()).unwrap_or_default();
        Some((busy.label.clone(), progress))
    }

    /// Marks the view busy and redraws it while git reports progress.
    pub(super) fn start_busy(&mut self, label: &str, cx: &mut Context<Self>) -> Arc<Mutex<String>> {
        let progress = Arc::new(Mutex::new(String::new()));
        self.busy = Some(Busy {
            label: t(cx, label),
            progress: progress.clone(),
        });
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(200))
                    .await;
                let going = this
                    .update(cx, |this, cx| {
                        cx.notify();
                        this.busy.is_some()
                    })
                    .unwrap_or(false);
                if !going {
                    break;
                }
            }
        })
        .detach();
        cx.notify();
        progress
    }

    pub(super) fn end_busy(&mut self, cx: &mut Context<Self>) {
        self.busy = None;
        cx.notify();
    }

    fn reporter(progress: Arc<Mutex<String>>) -> impl Fn(&str) + Sync {
        move |line: &str| {
            if let Ok(mut p) = progress.lock() {
                *p = line.to_string();
            }
        }
    }

    // Fetch, pull and push.

    pub fn fetch(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_busy() {
            return;
        }
        let progress = self.start_busy("busy-fetch", cx);
        let repo = self.path.clone();
        let logins = settings(cx).github_accounts.clone();
        spawn_op(
            window,
            cx,
            move || rumbo_core::sync::fetch(&repo, &logins, &Self::reporter(progress)),
            |this, result, window, cx| {
                this.end_busy(cx);
                match result {
                    Ok(out) if out.updated == 0 && out.removed == 0 => {
                        notify_info(window, t(cx, "fetch-nothing"), cx)
                    }
                    Ok(out) => notify_ok(
                        window,
                        ta(
                            cx,
                            "fetch-done",
                            [
                                ("count", out.updated.into()),
                                ("removed", out.removed.into()),
                            ],
                        ),
                        cx,
                    ),
                    Err(e) => show_error(window, t(cx, "error-title-fetch"), &e, cx),
                }
                this.reload(cx);
            },
        );
    }

    pub fn pull(&mut self, mode: PullMode, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_busy() {
            return;
        }
        let progress = self.start_busy("busy-pull", cx);
        let repo = self.path.clone();
        let logins = settings(cx).github_accounts.clone();
        spawn_op(
            window,
            cx,
            move || rumbo_core::sync::pull(&repo, &logins, mode, &Self::reporter(progress)),
            |this, result, window, cx| {
                this.end_busy(cx);
                match result {
                    Ok(PullOutcome::UpToDate) => notify_info(window, t(cx, "pull-up-to-date"), cx),
                    Ok(PullOutcome::Updated { commits, from }) => notify_ok(
                        window,
                        ta(
                            cx,
                            "pull-done",
                            [("count", commits.into()), ("from", from.into())],
                        ),
                        cx,
                    ),
                    Ok(PullOutcome::Conflicts(n)) => this.stopped_with_conflicts(n, window, cx),
                    Err(e) if problem::of(&e) == Problem::PullDiverged => {
                        this.ask_pull_mode(window, cx)
                    }
                    Err(e) => show_error(window, t(cx, "error-title-pull"), &e, cx),
                }
                this.reload(cx);
            },
        );
    }

    /// Both sides have new commits and git's config does not say how to
    /// join them: ask.
    fn ask_pull_mode(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let weak = cx.entity().downgrade();
        let pick = |mode: PullMode| {
            let weak = weak.clone();
            move |window: &mut Window, cx: &mut App| {
                weak.update(cx, |this, cx| this.pull(mode, window, cx)).ok();
            }
        };
        choose(
            window,
            t(cx, "pull-diverged-title"),
            t(cx, "pull-diverged-body"),
            vec![
                Choice::new(t(cx, "pull-rebase"), false, pick(PullMode::Rebase)),
                Choice::new(t(cx, "pull-merge"), true, pick(PullMode::Merge)),
            ],
            cx,
        );
    }

    pub fn push(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_busy() {
            return;
        }
        let repo = self.path.clone();
        spawn_op(
            window,
            cx,
            move || rumbo_core::sync::push_plan(&repo),
            |this, result, window, cx| {
                let plan = match result {
                    Ok(plan) => plan,
                    Err(e) => return show_error(window, t(cx, "error-title-push"), &e, cx),
                };
                let Some(branch) = plan.branch.clone() else {
                    let e = Error::Git("fatal: You are not currently on a branch.".into());
                    return show_error(window, t(cx, "error-title-push"), &e, cx);
                };
                let Some(remote) = plan.default_remote.clone() else {
                    let e = Error::Git("fatal: this repository does not have any remotes".into());
                    return show_error(window, t(cx, "error-title-push"), &e, cx);
                };
                match &plan.upstream {
                    None => {
                        let weak = cx.entity().downgrade();
                        let title = ta(
                            cx,
                            "publish-title",
                            [
                                ("branch", branch.clone().into()),
                                ("remote", remote.clone().into()),
                            ],
                        );
                        let body = ta(
                            cx,
                            "publish-body",
                            [
                                ("branch", branch.into()),
                                ("remote", remote.clone().into()),
                                ("count", plan.ahead.into()),
                            ],
                        );
                        confirm(
                            window,
                            title,
                            body,
                            t(cx, "publish"),
                            false,
                            cx,
                            move |window, cx| {
                                let remote = remote.clone();
                                weak.update(cx, |this, cx| this.publish(remote, window, cx))
                                    .ok();
                            },
                        );
                    }
                    Some(up) if plan.ahead == 0 => notify_info(
                        window,
                        ta(cx, "push-nothing", [("target", up.name.clone().into())]),
                        cx,
                    ),
                    Some(_) => this.run_push(None, None, window, cx),
                }
            },
        );
    }

    fn publish(&mut self, remote: String, window: &mut Window, cx: &mut Context<Self>) {
        self.run_push(Some(remote), None, window, cx);
    }

    /// Pushes to the upstream, or publishes to `remote`; `then` runs after a
    /// successful push.
    pub(super) fn run_push(
        &mut self,
        publish: Option<String>,
        then: Option<AfterPush>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_busy() {
            return;
        }
        let progress = self.start_busy("busy-push", cx);
        let repo = self.path.clone();
        let logins = settings(cx).github_accounts.clone();
        spawn_op(
            window,
            cx,
            move || {
                let report = Self::reporter(progress);
                match &publish {
                    Some(remote) => rumbo_core::sync::publish(&repo, &logins, remote, &report),
                    None => rumbo_core::sync::push(&repo, &logins, &report),
                }
            },
            |this, result, window, cx| {
                this.end_busy(cx);
                match result {
                    Ok(out) => {
                        notify_ok(
                            window,
                            ta(
                                cx,
                                "push-done",
                                [("count", out.commits.into()), ("target", out.target.into())],
                            ),
                            cx,
                        );
                        if let Some(then) = then {
                            then(this, window, cx);
                        }
                    }
                    Err(e) if problem::of(&e) == Problem::PushRejected => {
                        let weak = cx.entity().downgrade();
                        choose(
                            window,
                            t(cx, "push-rejected-title"),
                            t(cx, "push-rejected-body"),
                            vec![Choice::new(t(cx, "pull-first"), true, move |window, cx| {
                                weak.update(cx, |this, cx| {
                                    this.pull(PullMode::Default, window, cx)
                                })
                                .ok();
                            })],
                            cx,
                        );
                    }
                    Err(e) => show_error(window, t(cx, "error-title-push"), &e, cx),
                }
                this.reload(cx);
            },
        );
    }

    /// Sends one tag, or all of them, to the default remote.
    pub fn push_tags(&mut self, tag: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_busy() {
            return;
        }
        let progress = self.start_busy("busy-push", cx);
        let repo = self.path.clone();
        let logins = settings(cx).github_accounts.clone();
        spawn_op(
            window,
            cx,
            move || {
                let plan = rumbo_core::sync::push_plan(&repo)?;
                let remote = plan.upstream.map(|u| u.remote).or(plan.default_remote);
                let Some(remote) = remote else {
                    return Err(Error::Git(
                        "fatal: this repository does not have any remotes".into(),
                    ));
                };
                rumbo_core::sync::push_tags(
                    &repo,
                    &logins,
                    &remote,
                    tag.as_deref(),
                    &Self::reporter(progress),
                )?;
                Ok((remote, tag))
            },
            |this, result, window, cx| {
                this.end_busy(cx);
                match result {
                    Ok((remote, Some(tag))) => notify_ok(
                        window,
                        ta(
                            cx,
                            "push-tag-done",
                            [("name", tag.into()), ("remote", remote.into())],
                        ),
                        cx,
                    ),
                    Ok((remote, None)) => notify_ok(
                        window,
                        ta(cx, "push-tags-done", [("remote", remote.into())]),
                        cx,
                    ),
                    Err(e) => show_error(window, t(cx, "error-title-push"), &e, cx),
                }
                this.reload(cx);
            },
        );
    }

    // Merge and rebase.

    pub fn merge_branch(&mut self, name: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(current) = self.current_branch() else {
            let e = Error::Git("fatal: You are not currently on a branch.".into());
            return show_error(window, t(cx, "error-title-merge"), &e, cx);
        };
        self.ask_integrate(name, current, false, window, cx);
    }

    pub fn rebase_onto(&mut self, name: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(current) = self.current_branch() else {
            let e = Error::Git("fatal: You are not currently on a branch.".into());
            return show_error(window, t(cx, "error-title-rebase"), &e, cx);
        };
        self.ask_integrate(name, current, true, window, cx);
    }

    /// Asks before merging `name` into `on` (or rebasing `on` onto `name`).
    /// When `on` is not the current branch, says so and switches to it
    /// first.
    pub(super) fn ask_integrate(
        &mut self,
        name: String,
        on: String,
        rebase: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if on == name {
            return;
        }
        let switch = self.current_branch().as_deref() != Some(on.as_str());
        let (title, body, ok) = if rebase {
            ("rebase-title", "rebase-body", "rebase")
        } else {
            ("merge-title", "merge-body", "merge")
        };
        let args = || {
            [
                ("name", name.clone().into()),
                ("current", on.clone().into()),
            ]
        };
        let title = ta(cx, title, args());
        let mut body = ta(cx, body, args());
        if switch {
            body.push_str("\n\n");
            body.push_str(&ta(cx, "switch-first", [("name", on.clone().into())]));
        }
        let weak = cx.entity().downgrade();
        confirm(
            window,
            title,
            body,
            t(cx, ok),
            false,
            cx,
            move |window, cx| {
                let (name, on) = (name.clone(), on.clone());
                weak.update(cx, |this, cx| {
                    if switch {
                        let branch = on_branch_name(&this.refs(), &on);
                        let then: AfterPush = Box::new(move |this, window, cx| {
                            this.run_merge(name, rebase, on, window, cx)
                        });
                        this.switch_then(branch, Some(then), window, cx);
                    } else {
                        this.run_merge(name, rebase, on, window, cx)
                    }
                })
                .ok();
            },
        );
    }

    fn run_merge(
        &mut self,
        name: String,
        rebase: bool,
        current: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_busy() {
            return;
        }
        self.start_busy(if rebase { "busy-rebase" } else { "busy-merge" }, cx);
        let repo = self.path.clone();
        let target = name.clone();
        spawn_op(
            window,
            cx,
            move || {
                if rebase {
                    rumbo_core::merge::rebase(&repo, &target)
                } else {
                    rumbo_core::merge::merge(&repo, &target)
                }
            },
            move |this, result, window, cx| {
                this.end_busy(cx);
                let args = [("name", name.into()), ("current", current.into())];
                match result {
                    Ok(Outcome::UpToDate) => notify_info(
                        window,
                        ta(
                            cx,
                            if rebase {
                                "rebase-up-to-date"
                            } else {
                                "merge-up-to-date"
                            },
                            args,
                        ),
                        cx,
                    ),
                    Ok(Outcome::Done) => notify_ok(
                        window,
                        ta(cx, if rebase { "rebase-done" } else { "merge-done" }, args),
                        cx,
                    ),
                    Ok(Outcome::Conflicts(n)) => this.stopped_with_conflicts(n, window, cx),
                    Err(e) => {
                        let title = if rebase {
                            "error-title-rebase"
                        } else {
                            "error-title-merge"
                        };
                        show_error(window, t(cx, title), &e, cx)
                    }
                }
                this.reload(cx);
            },
        );
    }

    // Conflicts.

    fn stopped_with_conflicts(
        &mut self,
        files: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        notify_info(
            window,
            ta(cx, "stopped-with-conflicts", [("count", files.into())]),
            cx,
        );
        self.right = Right::Conflicts;
        self.panel_open = true;
        self.selected = None;
        cx.notify();
    }

    /// Shows the conflicts panel.
    pub fn show_conflicts(&mut self, cx: &mut Context<Self>) {
        self.right = Right::Conflicts;
        self.panel_open = true;
        self.selected = None;
        cx.notify();
    }

    pub fn continue_operation(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_busy() {
            return;
        }
        let Some(summary) = self.summary().cloned() else {
            return;
        };
        let key = operation_key(self.op_state.as_ref());
        self.start_busy("busy-continue", cx);
        let (repo, git_dir) = (summary.path, summary.git_dir);
        spawn_op(
            window,
            cx,
            move || rumbo_core::merge::continue_operation(&repo, &git_dir),
            move |this, result, window, cx| {
                this.end_busy(cx);
                match result {
                    Ok(Outcome::Conflicts(n)) => this.stopped_with_conflicts(n, window, cx),
                    Ok(_) => {
                        notify_ok(window, t(cx, &format!("finished-{key}")), cx);
                        if this.right == Right::Conflicts {
                            this.panel_open = false;
                        }
                    }
                    Err(e) => show_error(window, t(cx, "error-title-continue"), &e, cx),
                }
                this.reload(cx);
            },
        );
    }

    pub fn abort_operation(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(summary) = self.summary().cloned() else {
            return;
        };
        let key = operation_key(self.op_state.as_ref());
        let weak = cx.entity().downgrade();
        confirm(
            window,
            t(cx, &format!("abort-{key}-title")),
            t(cx, &format!("abort-{key}-body")),
            t(cx, &format!("abort-{key}")),
            true,
            cx,
            move |window, cx| {
                let (repo, git_dir) = (summary.path.clone(), summary.git_dir.clone());
                weak.update(cx, |this, cx| {
                    this.start_busy("busy-abort", cx);
                    spawn_op(
                        window,
                        cx,
                        move || rumbo_core::merge::abort_operation(&repo, &git_dir),
                        move |this, result, window, cx| {
                            this.end_busy(cx);
                            match result {
                                Ok(()) => {
                                    notify_ok(window, t(cx, &format!("aborted-{key}")), cx);
                                    if this.right == Right::Conflicts {
                                        this.panel_open = false;
                                    }
                                }
                                Err(e) => show_error(window, t(cx, "error-title-abort"), &e, cx),
                            }
                            this.reload(cx);
                        },
                    );
                })
                .ok();
            },
        );
    }

    // Stash.

    pub fn save_stash(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.changes.is_empty() {
            return notify_info(window, t(cx, "stash-nothing"), cx);
        }
        let spec = FormSpec {
            title: t(cx, "stash-save-title"),
            ok_label: t(cx, "stash-save"),
            context: Some(t(cx, "stash-save-context")),
            placeholder: t(cx, "stash-message"),
            value: String::new(),
            check: Some((t(cx, "stash-untracked"), true)),
            message: None,
            existing: Vec::new(),
            free_text: true,
            prefixes: Vec::new(),
            link: None,
        };
        let this = cx.entity().downgrade();
        NameForm::open(spec, window, cx, move |values, window, cx| {
            this.update(cx, |this, cx| {
                let repo = this.path.clone();
                let message = values.name.clone();
                let untracked = values.checked;
                spawn_op(
                    window,
                    cx,
                    move || rumbo_core::stash::save(&repo, Some(&message), untracked),
                    |this, result, window, cx| {
                        match result {
                            Ok(true) => notify_ok(window, t(cx, "stash-saved"), cx),
                            Ok(false) => notify_info(window, t(cx, "stash-nothing"), cx),
                            Err(e) => show_error(window, t(cx, "error-title-stash"), &e, cx),
                        }
                        this.reload(cx);
                    },
                );
            })
            .ok();
        });
    }

    /// "Pop": applies the most recent stash and deletes it.
    pub fn pop_latest_stash(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.stashes.first().cloned() {
            Some(stash) => self.apply_stash(stash, true, window, cx),
            None => notify_info(window, t(cx, "stash-empty"), cx),
        }
    }

    pub fn apply_stash(
        &mut self,
        stash: Stash,
        pop: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let repo = self.path.clone();
        spawn_op(
            window,
            cx,
            move || {
                let index = rumbo_core::stash::index_of(&repo, &stash.id)?;
                rumbo_core::stash::apply(&repo, index, pop)
            },
            move |this, result, window, cx| {
                match result {
                    Ok(Outcome::Conflicts(n)) => this.stopped_with_conflicts(n, window, cx),
                    Ok(_) => notify_ok(
                        window,
                        t(cx, if pop { "stash-popped" } else { "stash-applied" }),
                        cx,
                    ),
                    Err(e) => show_error(window, t(cx, "error-title-stash"), &e, cx),
                }
                this.reload(cx);
            },
        );
    }

    pub fn drop_stash(&mut self, stash: Stash, window: &mut Window, cx: &mut Context<Self>) {
        let weak = cx.entity().downgrade();
        let title = ta(
            cx,
            "stash-drop-title",
            [("name", stash.message.clone().into())],
        );
        confirm(
            window,
            title,
            t(cx, "stash-drop-body"),
            t(cx, "delete"),
            true,
            cx,
            move |window, cx| {
                let id = stash.id.clone();
                weak.update(cx, |this, cx| {
                    let repo = this.path.clone();
                    spawn_op(
                        window,
                        cx,
                        move || {
                            let index = rumbo_core::stash::index_of(&repo, &id)?;
                            rumbo_core::stash::drop(&repo, index)
                        },
                        |this, result, window, cx| {
                            match result {
                                Ok(()) => notify_ok(window, t(cx, "stash-dropped"), cx),
                                Err(e) => show_error(window, t(cx, "error-title-stash"), &e, cx),
                            }
                            this.reload(cx);
                        },
                    );
                })
                .ok();
            },
        );
    }

    /// Shows what a stash saved, in the right panel.
    pub fn show_stash(&mut self, stash: &Stash, cx: &mut Context<Self>) {
        let id = stash.id.clone();
        self.detail.update(cx, |d, cx| d.show_stash(id, cx));
        self.selected = None;
        self.selected_stash = Some(stash.index);
        self.right = Right::Detail;
        self.panel_open = true;
        cx.notify();
    }

    // Compare and file history.

    /// Branch names to compare: local first, then remote.
    fn branch_names(&self) -> Vec<String> {
        let refs = self.refs();
        let mut out: Vec<String> = refs
            .iter()
            .filter(|r| r.kind == RefKind::Local)
            .map(|r| r.name.clone())
            .collect();
        out.extend(
            refs.iter()
                .filter(|r| r.kind == RefKind::Remote)
                .map(|r| r.name.clone()),
        );
        out
    }

    /// Compares the current branch with `other` in the right panel.
    pub fn compare_with(&mut self, other: Option<String>, cx: &mut Context<Self>) {
        let current = self
            .current_branch()
            .or_else(|| self.summary().and_then(|s| s.head.clone()))
            .unwrap_or_default();
        self.compare_pair(current, other, cx);
    }

    /// Compares two branches in the right panel (`other` defaults to the
    /// base branch).
    pub fn compare_pair(&mut self, current: String, other: Option<String>, cx: &mut Context<Self>) {
        let base = self.summary().and_then(|s| s.base_branch.clone());
        let other = other
            .or_else(|| base.filter(|b| *b != current))
            .unwrap_or_default();
        let names = self.branch_names();
        self.compare_panel.update(cx, |p, cx| {
            p.set_branches(names);
            p.show(current, other, cx);
        });
        self.right = Right::Compare;
        self.panel_open = true;
        self.selected = None;
        cx.notify();
    }

    /// Shows the history of a file in the right panel.
    pub fn show_history(&mut self, path: String, cx: &mut Context<Self>) {
        self.history_panel.update(cx, |p, cx| p.show(path, cx));
        self.right = Right::History;
        self.panel_open = true;
        cx.notify();
    }
}

/// The local branch name to switch to for `name`: itself when it is a local
/// branch, the branch part of a remote one (`origin/x` -> `x`).
pub(super) fn on_branch_name(refs: &[rumbo_core::Ref], name: &str) -> String {
    refs.iter()
        .find(|r| r.name == name && r.kind == RefKind::Remote)
        .map(|r| rumbo_core::branch_name(r).to_string())
        .unwrap_or_else(|| name.to_string())
}
