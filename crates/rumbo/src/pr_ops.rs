//! Pull requests in the repository view: the section in the left column,
//! opening one in the right panel, checking out its branch and creating a
//! new one from the current branch. Nothing here touches the network until
//! the person opens the section, refreshes it or creates a pull request;
//! then, only while checks are running, the list is read again every minute.

use std::rc::Rc;
use std::time::Duration;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::{
    ActiveTheme as _, Icon, IconName, Selectable as _, Sizable as _, WindowExt as _, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use rumbo_core::forge::{
    self, Checks, Filter, Forge, ForgeError, NewPr, PrState, PullRequest, Unavailable,
};
use rumbo_core::{Error, RefKind};

use super::{RepoView, Right, Section};
use crate::ops::{Choice, choose, confirm, notify_ok, show_error, spawn_op};
use crate::pr_form::{PrForm, PrFormSpec};
use crate::pr_panel::{checks_look, state_look};
use crate::pr_text::{command_box, forge_problem_text, noun, show_forge_error, unavailable_text};
use crate::state::{i18n, t, ta};

/// What the pull request section shows.
#[derive(Default)]
pub enum PrStatus {
    /// Not asked yet: the section was never opened.
    #[default]
    Idle,
    Loading,
    Unavailable(Unavailable),
    Ready(Rc<Vec<PullRequest>>),
    Failed(ForgeError),
}

/// Pull request state of one repository view.
#[derive(Default)]
pub struct Prs {
    pub status: PrStatus,
    pub filter: Filter,
    /// Found on the first load; kept until a refresh.
    pub forge: Option<Forge>,
    pub generation: u64,
    /// The remote's branches changed since the list was read.
    pub old: bool,
    /// The pull request shown in the right panel.
    pub selected: Option<u64>,
    /// Open this one once the list arrives (just created).
    pub open_after: Option<u64>,
}

/// Between looks at checks that are running.
const CHECKS_EVERY: Duration = Duration::from_secs(60);

type WithForge = Box<dyn FnOnce(&mut RepoView, Forge, &mut Window, &mut Context<RepoView>)>;

impl RepoView {
    /// Loads the list the first time the section is shown, and again when it
    /// got old while folded.
    pub(super) fn ensure_prs(&mut self, cx: &mut Context<Self>) {
        if matches!(self.prs.status, PrStatus::Idle) {
            self.load_prs(false, cx);
        } else if std::mem::take(&mut self.prs.old) {
            self.read_prs(cx);
        }
    }

    /// Branches moved on the remote: pull requests were probably opened or
    /// merged. Read again if the section is open, else when it is opened.
    pub(super) fn remote_moved(&mut self, cx: &mut Context<Self>) {
        if matches!(self.prs.status, PrStatus::Ready(_)) {
            self.prs.old = true;
            if self.section_seen(Section::PullRequests, cx) {
                self.ensure_prs(cx);
            }
        }
    }

    /// Reads the list (and, on a refresh, which forge and login again).
    pub(super) fn load_prs(&mut self, refresh: bool, cx: &mut Context<Self>) {
        if refresh {
            self.prs.forge = None;
        }
        self.prs.status = PrStatus::Loading;
        self.read_prs(cx);
    }

    /// Reads the list again, keeping the one on screen until it arrives.
    pub(super) fn read_prs(&mut self, cx: &mut Context<Self>) {
        self.prs.generation += 1;
        let generation = self.prs.generation;
        let quiet = matches!(self.prs.status, PrStatus::Ready(_));
        if !quiet {
            self.prs.status = PrStatus::Loading;
        }
        let known = self.prs.forge.clone();
        let filter = self.prs.filter;
        let repo = self.path.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let forge = match known {
                        Some(f) => f,
                        None => forge::detect(&repo)?,
                    };
                    let list = forge::list(&forge, &repo, filter);
                    Ok::<_, Unavailable>((forge, list))
                })
                .await;
            this.update(cx, |this, cx| {
                if this.prs.generation != generation {
                    return;
                }
                match result {
                    // Offline for a moment: what was read stays.
                    Err(_) | Ok((_, Err(_))) if quiet => this.watch_checks(cx),
                    Err(u) => {
                        this.prs.forge = None;
                        this.prs.status = PrStatus::Unavailable(u);
                    }
                    Ok((forge, list)) => {
                        this.prs.forge = Some(forge.clone());
                        match list {
                            Ok(list) => {
                                let open = this
                                    .prs
                                    .open_after
                                    .take()
                                    .and_then(|n| list.iter().find(|p| p.number == n).cloned());
                                // The one shown changed: read it again too.
                                let shown = this.pr_panel.read(cx).detail();
                                let news = shown.is_some_and(|d| {
                                    let now = list.iter().find(|p| p.number == d.pr.number);
                                    now.is_some_and(|p| p.checks != d.pr.checks)
                                });
                                this.prs.status = PrStatus::Ready(Rc::new(list));
                                if let Some(pr) = open {
                                    this.open_pr(pr, cx);
                                } else if news && quiet {
                                    this.pr_panel.update(cx, |p, cx| p.refresh(cx));
                                }
                                this.watch_checks(cx);
                            }
                            Err(e) => this.prs.status = PrStatus::Failed(e),
                        }
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// While the section shows checks running, reads the list again every
    /// minute, only with Rumbo in front.
    fn watch_checks(&mut self, cx: &mut Context<Self>) {
        let generation = self.prs.generation;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(CHECKS_EVERY).await;
            loop {
                let again = this.update(cx, |this, cx| {
                    let running = match &this.prs.status {
                        PrStatus::Ready(l) => l.iter().any(|p| p.checks == Checks::Pending),
                        _ => false,
                    };
                    if this.prs.generation != generation || !running {
                        return false;
                    }
                    let seen = this.section_seen(Section::PullRequests, cx);
                    if seen && cx.active_window().is_some() {
                        this.read_prs(cx);
                        return false;
                    }
                    true
                });
                if !again.unwrap_or(false) {
                    break;
                }
                // Due, but nobody is looking: as soon as they are back.
                cx.background_executor().timer(Duration::from_secs(2)).await;
            }
        })
        .detach();
    }

    /// The panel read one in full: the list says the same.
    pub(super) fn pr_was_read(&mut self, cx: &mut Context<Self>) {
        let Some(detail) = self.pr_panel.read(cx).detail() else {
            return;
        };
        if let PrStatus::Ready(list) = &mut self.prs.status
            && let Some(i) = list.iter().position(|p| p.number == detail.pr.number)
            && list[i] != detail.pr
        {
            Rc::make_mut(list)[i] = detail.pr.clone();
            cx.notify();
        }
    }

    fn set_pr_filter(&mut self, filter: Filter, cx: &mut Context<Self>) {
        if self.prs.filter != filter {
            self.prs.filter = filter;
            self.load_prs(false, cx);
        }
    }

    /// A click on one: shows it, with the comment left half written there.
    pub(super) fn click_pr(
        &mut self,
        pr: PullRequest,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.pr_panel
            .update(cx, |p, cx| p.swap_comment(pr.number, window, cx));
        self.open_pr(pr, cx)
    }

    /// Shows a pull request in the right panel.
    pub(super) fn open_pr(&mut self, pr: PullRequest, cx: &mut Context<Self>) {
        let Some(forge) = self.prs.forge.clone() else {
            return;
        };
        self.prs.selected = Some(pr.number);
        self.selected = None;
        self.selected_stash = None;
        self.pr_panel.update(cx, |p, cx| p.show(forge, pr, cx));
        self.right = Right::PullRequest;
        self.panel_open = true;
        cx.notify();
    }

    /// Palette and `Mod+Alt+3`: shows the section and loads it.
    pub(super) fn show_prs(&mut self, cx: &mut Context<Self>) {
        self.open[Section::PullRequests as usize] = true;
        self.ensure_prs(cx);
        cx.notify();
    }

    /// Checks out a pull request's branch, as safely as switching branches:
    /// git refuses when uncommitted changes would be lost.
    pub(super) fn checkout_pr(&mut self, number: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(forge) = self.prs.forge.clone() else {
            return;
        };
        if self.is_busy() {
            return;
        }
        let progress = self.start_busy("busy-checkout", cx);
        drop(progress);
        self.pr_panel.update(cx, |p, cx| {
            p.busy = true;
            cx.notify();
        });
        let repo = self.path.clone();
        let carry = !self.changes.is_empty();
        spawn_op(
            window,
            cx,
            move || {
                forge::checkout(&forge, &repo, number)?;
                Ok(rumbo_core::sync::current_branch(&repo).unwrap_or_default())
            },
            move |this, result, window, cx| {
                this.end_busy(cx);
                this.pr_panel.update(cx, |p, cx| {
                    p.busy = false;
                    cx.notify();
                });
                match result {
                    Ok(branch) => {
                        let id = if carry {
                            "pr-checked-out-carry"
                        } else {
                            "pr-checked-out"
                        };
                        notify_ok(window, ta(cx, id, [("branch", branch.into())]), cx);
                    }
                    Err(e) => {
                        let title = ta(cx, "error-title-pr-checkout", [("number", number.into())]);
                        // Not installed or not logged in: say so plainly.
                        if let Error::Spawn(text) = &e
                            && let Some(f) = this.prs.forge.clone()
                        {
                            let fe = ForgeError {
                                kind: f.kind,
                                host: f.host,
                                problem: forge::explain(text),
                                raw: text.clone(),
                            };
                            show_forge_error(window, title, &fe, cx);
                        } else if let Error::Git(text) = &e
                            && matches!(
                                forge::explain(text),
                                forge::Problem::NotLoggedIn | forge::Problem::Network
                            )
                            && let Some(f) = this.prs.forge.clone()
                        {
                            let fe = ForgeError {
                                kind: f.kind,
                                host: f.host,
                                problem: forge::explain(text),
                                raw: text.clone(),
                            };
                            show_forge_error(window, title, &fe, cx);
                        } else {
                            show_error(window, title, &e, cx);
                        }
                    }
                }
                this.reload(cx);
            },
        );
    }

    /// Runs `then` with the repository's forge, finding it first when the
    /// section was never opened. Explains when there is none.
    fn with_forge(&mut self, window: &mut Window, cx: &mut Context<Self>, then: WithForge) {
        if let Some(forge) = self.prs.forge.clone() {
            return then(self, forge, window, cx);
        }
        let repo = self.path.clone();
        cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { forge::detect(&repo) })
                .await;
            this.update_in(cx, |this, window, cx| match result {
                Ok(forge) => {
                    this.prs.forge = Some(forge.clone());
                    then(this, forge, window, cx);
                }
                Err(u) => {
                    let (text, command) = unavailable_text(&u, cx);
                    let title = t(cx, "pr-create-title");
                    let ok = t(cx, "ok");
                    crate::glass::open_alert(window, cx, move |alert, _, cx| {
                        let command = command.clone().map(|c| command_box(c, cx));
                        alert
                            .width(px(500.0))
                            .title(SharedString::from(title.clone()))
                            .description(SharedString::from(text.clone()))
                            .when_some(command, |d, c| d.child(c))
                            .ok_text(ok.clone())
                    });
                }
            })
            .ok();
        })
        .detach();
    }

    /// Palette, the section's `+` button: create a pull request from the
    /// current branch. Publishes or pushes the branch first if needed.
    pub(super) fn create_pr(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_busy() {
            return;
        }
        let Some(branch) = self.current_branch() else {
            let e = Error::Git("fatal: You are not currently on a branch.".into());
            return show_error(window, t(cx, "pr-create-title"), &e, cx);
        };
        self.create_pr_for(branch, window, cx);
    }

    /// Creates a pull request from `branch`, which must be checked out.
    pub(super) fn create_pr_for(
        &mut self,
        branch: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.with_forge(
            window,
            cx,
            Box::new(move |this, forge, window, cx| this.prepare_pr(forge, branch, window, cx)),
        );
    }

    /// Checks the branch is on the remote, then opens the form.
    fn prepare_pr(
        &mut self,
        forge: Forge,
        branch: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let repo = self.path.clone();
        let remote = forge.remote.clone();
        spawn_op(
            window,
            cx,
            move || {
                let plan = rumbo_core::sync::push_plan(&repo)?;
                let base = forge::default_branch(&repo, &remote);
                Ok((plan, base))
            },
            move |this, result, window, cx| {
                let (plan, default_base) = match result {
                    Ok(r) => r,
                    Err(e) => return show_error(window, t(cx, "pr-create-title"), &e, cx),
                };
                if plan.branch.as_deref() != Some(branch.as_str()) {
                    return;
                }
                let open_form: super::repo_ops::AfterPush = {
                    let (forge, branch, default_base) =
                        (forge.clone(), branch.clone(), default_base.clone());
                    Box::new(move |this, window, cx| {
                        this.open_pr_form(forge, branch, default_base, window, cx)
                    })
                };
                let weak = cx.entity().downgrade();
                match &plan.upstream {
                    None => {
                        let remote = forge.remote.clone();
                        let title = t(cx, "pr-publish-first-title");
                        let body = ta(
                            cx,
                            "pr-publish-first-body",
                            [
                                ("branch", branch.clone().into()),
                                ("remote", remote.clone().into()),
                            ],
                        );
                        let open_form = std::cell::RefCell::new(Some(open_form));
                        confirm(
                            window,
                            title,
                            body,
                            t(cx, "pr-publish-and-continue"),
                            false,
                            cx,
                            move |window, cx| {
                                let then = open_form.borrow_mut().take();
                                let remote = remote.clone();
                                weak.update(cx, |this, cx| {
                                    this.run_push(Some(remote), then, window, cx)
                                })
                                .ok();
                            },
                        );
                    }
                    Some(up) if plan.ahead > 0 => {
                        let body = ta(
                            cx,
                            "pr-push-first-body",
                            [
                                ("count", plan.ahead.into()),
                                ("target", up.name.clone().into()),
                            ],
                        );
                        let push_then = Rc::new(std::cell::RefCell::new(Some(open_form)));
                        let skip = {
                            let (weak, forge, branch, base) = (
                                weak.clone(),
                                forge.clone(),
                                branch.clone(),
                                default_base.clone(),
                            );
                            move |window: &mut Window, cx: &mut App| {
                                let (forge, branch, base) =
                                    (forge.clone(), branch.clone(), base.clone());
                                weak.update(cx, |this, cx| {
                                    this.open_pr_form(forge, branch, base, window, cx)
                                })
                                .ok();
                            }
                        };
                        let push = move |window: &mut Window, cx: &mut App| {
                            let then = push_then.borrow_mut().take();
                            weak.update(cx, |this, cx| this.run_push(None, then, window, cx))
                                .ok();
                        };
                        choose(
                            window,
                            t(cx, "pr-push-first-title"),
                            body,
                            vec![
                                Choice::new(t(cx, "pr-continue-without-push"), false, skip),
                                Choice::new(t(cx, "pr-push-and-continue"), true, push),
                            ],
                            cx,
                        );
                    }
                    Some(_) => open_form(this, window, cx),
                }
            },
        );
    }

    fn open_pr_form(
        &mut self,
        forge: Forge,
        branch: String,
        default_base: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let remote_prefix = format!("{}/", forge.remote);
        let mut bases: Vec<String> = self
            .refs()
            .iter()
            .filter(|r| r.kind == RefKind::Remote)
            .filter_map(|r| r.name.strip_prefix(&remote_prefix))
            .filter(|n| *n != "HEAD" && *n != branch)
            .map(str::to_string)
            .collect();
        let base = default_base
            .or_else(|| self.summary().and_then(|s| s.base_branch.clone()))
            .filter(|b| *b != branch)
            .or_else(|| bases.first().cloned())
            .unwrap_or_else(|| "main".into());
        if !bases.contains(&base) {
            bases.insert(0, base.clone());
        }
        // The last commit's subject when the branch has its own commits,
        // else the branch name.
        let pr_title = self
            .loaded
            .as_ref()
            .filter(|l| l.snap.summary.ahead > 0)
            .and_then(|l| {
                let head = l.snap.summary.head.as_ref()?;
                l.snap.commits.iter().find(|c| &c.id == head)
            })
            .map(|c| c.subject.clone())
            .unwrap_or_else(|| branch.clone());
        let pr_title = self.title_with_task(pr_title, &branch, cx);
        let n = noun(forge.kind);
        let spec = PrFormSpec {
            title: t(cx, &format!("{n}-create-title")),
            head: branch,
            base,
            bases,
            pr_title,
            body: String::new(),
        };
        let weak = cx.entity().downgrade();
        PrForm::open(spec, window, cx, move |new, window, cx| {
            let forge = forge.clone();
            weak.update(cx, |this, cx| this.submit_pr(forge, new, window, cx))
                .ok();
        });
    }

    fn submit_pr(&mut self, forge: Forge, new: NewPr, window: &mut Window, cx: &mut Context<Self>) {
        let progress = self.start_busy("busy-create-pr", cx);
        drop(progress);
        let repo = self.path.clone();
        let kind = forge.kind;
        cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { forge::create(&forge, &repo, &new) })
                .await;
            this.update_in(cx, |this, window, cx| {
                this.end_busy(cx);
                let n = noun(kind);
                match result {
                    Ok(created) => {
                        let message = match created.number {
                            Some(number) => {
                                ta(cx, &format!("{n}-created"), [("number", number.into())])
                            }
                            None => t(cx, &format!("{n}-created-no-number")),
                        };
                        let url = created.url.clone();
                        let open_label = t(cx, "pr-open-browser");
                        let mut note = Notification::success(message);
                        if !url.is_empty() {
                            note = note.action(move |_, _, _| {
                                let url = url.clone();
                                Button::new("open-created-pr")
                                    .small()
                                    .primary()
                                    .label(open_label.clone())
                                    .on_click(move |_, _, cx| cx.open_url(&url))
                            });
                        }
                        window.push_notification(note, cx);
                        this.open[Section::PullRequests as usize] = true;
                        this.prs.open_after = created.number;
                        this.load_prs(false, cx);
                    }
                    Err(e) => {
                        show_forge_error(window, t(cx, &format!("{n}-create-failed")), &e, cx)
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    // Rendering.

    /// Open ones or mine, once it is known where they are.
    pub(super) fn pr_filters(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let show_filters = matches!(
            self.prs.status,
            PrStatus::Loading | PrStatus::Ready(_) | PrStatus::Failed(_)
        ) && self.prs.forge.is_some();
        show_filters.then(|| {
            let filter = self.prs.filter;
            let pill = |id: &'static str, label: String, value: Filter, cx: &mut Context<Self>| {
                Button::new(id)
                    .xsmall()
                    .ghost()
                    .selected(filter == value)
                    .label(label)
                    .on_click(cx.listener(move |this, _, _, cx| this.set_pr_filter(value, cx)))
            };
            h_flex()
                .pl(px(24.0))
                .pr_3()
                .pb_1()
                .gap_1()
                .child(pill(
                    "pr-filter-open",
                    t(cx, "pr-filter-open"),
                    Filter::Open,
                    cx,
                ))
                .child(pill(
                    "pr-filter-mine",
                    t(cx, "pr-filter-mine"),
                    Filter::Mine,
                    cx,
                ))
                .into_any_element()
        })
    }

    /// The section's content in the left column.
    pub(super) fn render_prs(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = cx.theme();
        let (muted_fg, danger) = (theme.muted_foreground, theme.danger);
        let note = |text: String, color: Hsla| {
            div()
                .pl(px(28.0))
                .pr_3()
                .pb_1()
                .text_xs()
                .text_color(color)
                .child(text)
                .into_any_element()
        };
        let mut out: Vec<AnyElement> = self.pr_filters(cx).into_iter().collect();
        match &self.prs.status {
            PrStatus::Idle | PrStatus::Loading => out.push(crate::skeletons::list(3)),
            PrStatus::Unavailable(u) => {
                let (text, command) = unavailable_text(u, cx);
                out.push(
                    v_flex()
                        .pl(px(28.0))
                        .pr_3()
                        .pb_2()
                        .gap_1p5()
                        .text_xs()
                        .text_color(muted_fg)
                        .child(text)
                        .when_some(command, |d, c| d.child(command_box(c, cx)))
                        .into_any_element(),
                );
            }
            PrStatus::Failed(e) => {
                let text = forge_problem_text(e, cx);
                let command = crate::pr_text::command_of(e);
                let switch = self.other_gh_accounts(e, cx);
                out.push(
                    v_flex()
                        .pl(px(28.0))
                        .pr_3()
                        .pb_2()
                        .gap_1p5()
                        .text_xs()
                        .text_color(danger)
                        .child(text)
                        .when_some(command, |d, c| d.child(command_box(c, cx)))
                        .children(switch)
                        .into_any_element(),
                );
            }
            PrStatus::Ready(list) => {
                let list = list.clone();
                if list.is_empty() {
                    let id = match self.prs.filter {
                        Filter::Open => "pr-none-open",
                        Filter::Mine => "pr-none-mine",
                    };
                    out.push(note(t(cx, id), muted_fg));
                }
                for (i, pr) in list.iter().enumerate() {
                    out.push(self.pr_row(i, pr, cx).into_any_element());
                }
            }
        }
        out
    }

    /// When `gh` could not find or open the repository and has other
    /// logins for its host: the repository may belong to one of them. Says
    /// so, with a button per login to make it `gh`'s active one.
    fn other_gh_accounts(&self, e: &ForgeError, cx: &mut Context<Self>) -> Option<AnyElement> {
        let forge = self.prs.forge.as_ref()?;
        if forge.kind != forge::Kind::GitHub
            || forge.others.is_empty()
            || !matches!(
                e.problem,
                forge::Problem::NotFound | forge::Problem::NoPermission
            )
        {
            return None;
        }
        let active = forge.login.clone().unwrap_or_default();
        let muted_fg = cx.theme().muted_foreground;
        let buttons = forge.others.iter().enumerate().map(|(i, login)| {
            let login = login.clone();
            Button::new(("gh-switch", i))
                .xsmall()
                .outline()
                .icon(IconName::CircleUser)
                .label(ta(
                    cx,
                    "pr-switch-account",
                    [("login", login.clone().into())],
                ))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.switch_gh_account(login.clone(), window, cx)
                }))
        });
        Some(
            v_flex()
                .gap_1p5()
                .text_color(muted_fg)
                .child(ta(cx, "pr-other-account", [("login", active.into())]))
                .child(h_flex().flex_wrap().gap_1().children(buttons))
                .into_any_element(),
        )
    }

    /// Makes `login` `gh`'s active account, after asking (it changes `gh`
    /// for every program), then reads the pull requests again.
    fn switch_gh_account(&mut self, login: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(forge) = self.prs.forge.clone() else {
            return;
        };
        let weak = cx.entity().downgrade();
        confirm(
            window,
            ta(cx, "pr-switch-title", [("login", login.clone().into())]),
            t(cx, "pr-switch-body"),
            t(cx, "pr-switch-ok"),
            false,
            cx,
            move |window, cx| {
                let (forge, login, weak) = (forge.clone(), login.clone(), weak.clone());
                let task = cx
                    .background_executor()
                    .spawn(async move { forge::switch_account(&forge, &login) });
                window
                    .spawn(cx, async move |cx| {
                        let result = task.await;
                        cx.update(|window, cx| {
                            weak.update(cx, |this, cx| match result {
                                Ok(()) => this.load_prs(true, cx),
                                Err(e) => {
                                    show_forge_error(window, t(cx, "pr-switch-failed"), &e, cx)
                                }
                            })
                            .ok();
                        })
                        .ok();
                    })
                    .detach();
            },
        );
    }

    fn pr_row(
        &self,
        i: usize,
        pr: &PullRequest,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (hover, muted_fg, active, fg) = (
            theme.list_hover,
            theme.muted_foreground,
            theme.list_active,
            theme.foreground,
        );
        let selected = self.prs.selected == Some(pr.number)
            && self.panel_open
            && self.right == Right::PullRequest;
        let (color, _) = state_look(pr, cx);
        let checks = checks_look(pr.checks, cx);
        let strings = i18n(cx);
        let dot = div()
            .flex_none()
            .mt(px(5.0))
            .size(px(8.0))
            .rounded_full()
            .border_1()
            .border_color(color)
            .when(!(pr.draft && pr.state == PrState::Open), |d| d.bg(color));
        let show = pr.clone();
        h_flex()
            .id(("pr", i))
            .pl(px(28.0))
            .pr_3()
            .py_1()
            .gap_2()
            .items_start()
            .rounded_md()
            .cursor_pointer()
            .when(selected, |d| d.bg(active))
            .hover(move |s| s.bg(hover))
            .on_click(
                cx.listener(move |this, _, window, cx| this.click_pr(show.clone(), window, cx)),
            )
            .child(dot)
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_sm()
                            .text_color(fg)
                            .truncate()
                            .child(pr.title.clone()),
                    )
                    .child(
                        h_flex()
                            .gap_1()
                            .text_xs()
                            .text_color(muted_fg)
                            .child(div().flex_1().min_w_0().truncate().child(format!(
                                "#{} · {} · {}",
                                pr.number,
                                pr.author,
                                strings.ago(pr.updated)
                            )))
                            .when_some(checks, |d, (c, icon, id)| {
                                d.child(
                                    div()
                                        .id(("pr-checks", i))
                                        .flex_none()
                                        .child(Icon::new(icon).xsmall().text_color(c))
                                        .tooltip({
                                            let tip = t(cx, id);
                                            move |window, cx| {
                                                gpui_kit::component::tooltip::Tooltip::new(
                                                    tip.clone(),
                                                )
                                                .build(window, cx)
                                            }
                                        }),
                                )
                            }),
                    ),
            )
    }

    /// Header buttons of the section: refresh and create.
    pub(super) fn pr_header_buttons(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if self.loaded.is_none() {
            return Vec::new();
        }
        let loading = matches!(self.prs.status, PrStatus::Loading);
        vec![
            Button::new("pr-refresh")
                .ghost()
                .xsmall()
                .icon(if loading {
                    IconName::LoaderCircle
                } else {
                    IconName::RefreshCw
                })
                .tooltip(t(cx, "pr-refresh"))
                .on_click(cx.listener(|this, _, _, cx| {
                    cx.stop_propagation();
                    this.open[Section::PullRequests as usize] = true;
                    this.load_prs(true, cx);
                    if this.panel_open && this.right == Right::PullRequest {
                        this.pr_panel.update(cx, |p, cx| p.refresh(cx));
                    }
                }))
                .into_any_element(),
            Button::new("pr-new")
                .ghost()
                .xsmall()
                .icon(IconName::Plus)
                .tooltip(t(cx, "pr-create-title"))
                .on_click(cx.listener(|this, _, window, cx| {
                    cx.stop_propagation();
                    this.create_pr(window, cx)
                }))
                .into_any_element(),
        ]
    }
}
