//! GitHub Actions in the repository view: the section under the tags with
//! what is running and what ran, and one of them in the right panel. Asks
//! GitHub only while the section or a run is open; as long as something is
//! not over, again every few seconds with Rumbo in front.

use std::rc::Rc;
use std::time::Duration;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{
    ActiveTheme as _, Icon, IconName, Selectable as _, Sizable as _, h_flex, v_flex,
};
use gpui_kit::*;

use rumbo_core::forge::{self, Forge, ForgeError, Kind, Run, RunState, Unavailable};

use super::{RepoView, Right, Section};
use crate::ops::notify_ok;
use crate::pr_text::unavailable_text;
use crate::pr_text::{command_box, command_of, forge_problem_text, show_forge_error};
use crate::run_panel::{RunEvent, run_look, span};
use crate::state::{i18n, now, t};

/// Between looks at what is not over yet.
const EVERY: Duration = Duration::from_secs(20);
/// How many the left column shows.
const LATEST: usize = 5;

#[derive(Default)]
pub enum RunsStatus {
    /// Not asked yet: the section was never opened.
    #[default]
    Idle,
    Loading,
    Unavailable(Unavailable),
    /// The repository is not on GitHub.
    Elsewhere,
    Ready(Rc<Vec<Run>>),
    Failed(ForgeError),
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Show {
    #[default]
    All,
    Active,
    Failed,
}

#[derive(Default)]
pub struct Runs {
    status: RunsStatus,
    show: Show,
    generation: u64,
}

impl Runs {
    /// Those of the chosen kind, once read, the newest first.
    pub fn shown(&self) -> Option<Vec<Run>> {
        let RunsStatus::Ready(list) = &self.status else {
            return None;
        };
        let wanted = |r: &&Run| match self.show {
            Show::All => true,
            Show::Active => r.state.active(),
            Show::Failed => r.state == RunState::Failed,
        };
        Some(list.iter().filter(wanted).cloned().collect())
    }

    /// How many are not over.
    pub fn active(&self) -> usize {
        match &self.status {
            RunsStatus::Ready(l) => l.iter().filter(|r| r.state.active()).count(),
            _ => 0,
        }
    }
}

impl RepoView {
    /// The section was opened: what it shows is read again, since runs
    /// change on their own.
    pub(super) fn ensure_runs(&mut self, cx: &mut Context<Self>) {
        self.read_runs(cx);
    }

    fn runs_seen(&self, cx: &App) -> bool {
        self.section_seen(Section::Actions, cx) || (self.panel_open && self.right == Right::Run)
    }

    /// Branches or tags changed on the remote: something probably started.
    pub(super) fn runs_moved(&mut self, cx: &mut Context<Self>) {
        if self.runs_seen(cx) {
            self.read_runs(cx);
        }
    }

    /// Reads the list, keeping the one on screen until it arrives.
    pub(super) fn read_runs(&mut self, cx: &mut Context<Self>) {
        self.runs.generation += 1;
        let generation = self.runs.generation;
        let quiet = matches!(self.runs.status, RunsStatus::Ready(_));
        if !quiet {
            self.runs.status = RunsStatus::Loading;
        }
        let known = self.prs.forge.clone();
        let repo = self.path.clone();
        let read = cx.background_executor().spawn(async move {
            let forge = match known {
                Some(f) => f,
                None => forge::detect(&repo)?,
            };
            let list = (forge.kind == Kind::GitHub).then(|| forge::runs(&forge, &repo));
            Ok::<_, Unavailable>((forge, list))
        });
        cx.spawn(async move |this, cx| {
            let result = read.await;
            this.update(cx, |this, cx| {
                if this.runs.generation != generation {
                    return;
                }
                this.runs.status = match result {
                    // Offline for a moment: what was read stays.
                    Err(_) | Ok((_, Some(Err(_)))) if quiet => return this.watch_runs(cx),
                    Err(u) => RunsStatus::Unavailable(u),
                    Ok((_, None)) => RunsStatus::Elsewhere,
                    Ok((_, Some(Err(e)))) => RunsStatus::Failed(e),
                    Ok((forge, Some(Ok(list)))) => {
                        this.prs.forge.get_or_insert(forge);
                        RunsStatus::Ready(Rc::new(list))
                    }
                };
                // The one in the panel goes on, or just ended.
                if this.panel_open && this.right == Right::Run {
                    this.run_panel.update(cx, |p, cx| {
                        if p.run().is_some_and(|r| r.state.active()) {
                            p.refresh(cx);
                        }
                    });
                }
                this.watch_runs(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// As long as something is not over, reads the list again now and then,
    /// only while it is on screen and Rumbo in front.
    fn watch_runs(&mut self, cx: &mut Context<Self>) {
        let generation = self.runs.generation;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(EVERY).await;
            loop {
                let again = this.update(cx, |this, cx| {
                    let shown = this.run_panel.read(cx).run();
                    let active = shown.is_some_and(|r| r.state.active());
                    if this.runs.generation != generation || !(active || this.runs.active() > 0) {
                        return false;
                    }
                    if this.runs_seen(cx) && cx.active_window().is_some() {
                        this.read_runs(cx);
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

    pub(super) fn open_run(&mut self, run: Run, cx: &mut Context<Self>) {
        let Some(forge) = self.prs.forge.clone() else {
            return;
        };
        self.selected = None;
        self.selected_stash = None;
        self.run_panel.update(cx, |p, cx| p.show(forge, run, cx));
        self.right = Right::Run;
        self.panel_open = true;
        cx.notify();
    }

    pub(super) fn on_run_event(
        &mut self,
        event: &RunEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            RunEvent::Close => self.close_panel(cx),
            RunEvent::Reveal(id) => {
                let id = id.clone();
                self.reveal_commit(&id, cx)
            }
            RunEvent::Read => self.run_was_read(cx),
            RunEvent::Again { all } => {
                let all = *all;
                self.change_run("run-done-again", window, cx, move |forge, repo, id| {
                    forge::rerun(forge, repo, id, all)
                })
            }
            RunEvent::Cancel => self.change_run("run-done-cancel", window, cx, forge::cancel_run),
        }
    }

    /// The panel read one in full: the list says the same.
    fn run_was_read(&mut self, cx: &mut Context<Self>) {
        let read = self.run_panel.read(cx).run().cloned();
        if let (Some(run), RunsStatus::Ready(list)) = (read, &mut self.runs.status)
            && let Some(i) = list.iter().position(|r| r.id == run.id)
            && list[i] != run
        {
            Rc::make_mut(list)[i] = run;
            cx.notify();
        }
    }

    fn change_run(
        &mut self,
        done: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
        work: impl FnOnce(&Forge, &std::path::Path, u64) -> Result<(), ForgeError> + Send + 'static,
    ) {
        let Some(id) = self.run_panel.read(cx).run().map(|r| r.id) else {
            return;
        };
        let Some(forge) = self.prs.forge.clone() else {
            return;
        };
        self.set_run_busy(true, cx);
        let repo = self.path.clone();
        let work = cx.background_executor().spawn(async move {
            let result = work(&forge, &repo, id);
            if result.is_ok() {
                // GitHub takes a moment to show it.
                std::thread::sleep(Duration::from_secs(3));
            }
            result
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = work.await;
            this.update_in(cx, |this, window, cx| {
                this.set_run_busy(false, cx);
                match result {
                    Ok(()) => notify_ok(window, t(cx, done), cx),
                    Err(e) => show_forge_error(window, t(cx, "run-failed-title"), &e, cx),
                }
                this.run_panel.update(cx, |p, cx| p.refresh(cx));
                this.read_runs(cx);
            })
            .ok();
        })
        .detach();
    }

    fn set_run_busy(&mut self, busy: bool, cx: &mut Context<Self>) {
        self.run_panel.update(cx, |p, cx| {
            p.busy = busy;
            cx.notify();
        });
    }

    // Rendering.

    /// All of them, those in progress or those that failed.
    pub(super) fn run_filters(&self, cx: &mut Context<Self>) -> AnyElement {
        let show = self.runs.show;
        let pill = |id: &'static str, value: Show, cx: &mut Context<Self>| {
            Button::new(id)
                .xsmall()
                .ghost()
                .selected(show == value)
                .label(t(cx, id))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.runs.show = value;
                    cx.notify();
                }))
        };
        h_flex()
            .pl(px(24.0))
            .pr_3()
            .pb_1()
            .gap_1()
            .child(pill("runs-all", Show::All, cx))
            .child(pill("runs-active", Show::Active, cx))
            .child(pill("runs-failed", Show::Failed, cx))
            .into_any_element()
    }

    /// The one in the right panel.
    pub(super) fn run_shown(&self, id: u64, cx: &App) -> bool {
        self.panel_open
            && self.right == Right::Run
            && self.run_panel.read(cx).run().is_some_and(|r| r.id == id)
    }

    pub(super) fn render_runs(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = cx.theme();
        let (muted_fg, danger) = (theme.muted_foreground, theme.danger);
        let note = |text: String, color: Hsla| {
            let place = v_flex().pl(px(28.0)).pr_3().pb_2().gap_1p5();
            place.text_xs().text_color(color).child(text)
        };
        let command = |c: Option<String>| c.map(|c| command_box(c, cx));
        match &self.runs.status {
            RunsStatus::Idle | RunsStatus::Loading => return vec![crate::skeletons::list(3)],
            RunsStatus::Elsewhere => {
                return vec![note(t(cx, "runs-elsewhere"), muted_fg).into_any_element()];
            }
            RunsStatus::Unavailable(u) => {
                let (text, c) = unavailable_text(u, cx);
                return vec![note(text, muted_fg).children(command(c)).into_any_element()];
            }
            RunsStatus::Failed(e) => {
                let text = note(forge_problem_text(e, cx), danger);
                return vec![text.children(command(command_of(e))).into_any_element()];
            }
            RunsStatus::Ready(_) => {}
        };
        let show = self.runs.show;
        let mut out = vec![self.run_filters(cx)];
        let shown = self.runs.shown().unwrap_or_default();
        if shown.is_empty() {
            let id = match show {
                Show::All => "runs-none",
                Show::Active => "runs-none-active",
                Show::Failed => "runs-none-failed",
            };
            out.push(note(t(cx, id), muted_fg).into_any_element());
        }
        // The latest; the rest, in the table.
        out.extend(shown.iter().take(LATEST).map(|r| self.run_row(r, cx)));
        if shown.len() > LATEST {
            out.push(self.see_more(Section::Actions, shown.len() - LATEST, cx));
        }
        out
    }

    fn run_row(&self, run: &Run, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let (hover, muted_fg, active) =
            (theme.list_hover, theme.muted_foreground, theme.list_active);
        let selected = self.run_shown(run.id, cx);
        let (color, icon, id) = run_look(run.state, cx);
        let time = match run.state {
            RunState::Running => span(now().saturating_sub(run.started)),
            _ => i18n(cx).ago(run.updated),
        };
        let show = run.clone();
        h_flex()
            .id(("run", run.id))
            .pl(px(28.0))
            .pr_3()
            .py_1()
            .gap_2()
            .items_start()
            .rounded_md()
            .cursor_pointer()
            .bg(if selected {
                active
            } else {
                transparent_black()
            })
            .hover(move |s| s.bg(hover))
            .on_click(cx.listener(move |this, _, _, cx| this.open_run(show.clone(), cx)))
            .child(
                div()
                    .flex_none()
                    .mt(px(3.0))
                    .child(Icon::new(icon).xsmall().text_color(color)),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_sm()
                            .truncate()
                            .child(format!("{} · {}", run.workflow, run.branch)),
                    )
                    .child(
                        h_flex()
                            .gap_1()
                            .text_xs()
                            .text_color(muted_fg)
                            .child(div().flex_none().text_color(color).child(t(cx, id)))
                            .child(div().min_w_0().truncate().child(format!("· {time}"))),
                    ),
            )
            .into_any_element()
    }

    pub(super) fn run_header_button(&self, cx: &mut Context<Self>) -> Button {
        let loading = matches!(self.runs.status, RunsStatus::Loading);
        Button::new("runs-refresh")
            .ghost()
            .xsmall()
            .icon(match loading {
                true => IconName::LoaderCircle,
                false => IconName::RefreshCw,
            })
            .tooltip(t(cx, "runs-refresh"))
            .on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.open[Section::Actions as usize] = true;
                this.read_runs(cx);
            }))
    }
}
