//! Right panel for one GitHub Actions run: how it goes, its jobs with their
//! steps, why a job failed, and running it again or stopping it.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, IconName, Sizable as _, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use rumbo_core::forge::{self, Forge, ForgeError, Job, Run, RunState};

use crate::pr_panel::chip;
use crate::pr_text::forge_problem_text;
use crate::smooth::SmoothScroll as _;
use crate::state::{i18n, now, t, ta};

#[derive(Clone)]
pub enum RunEvent {
    Close,
    /// Show its commit in the graph.
    Reveal(String),
    /// It was read: the list may know less.
    Read,
    /// Run again what did not pass, or all of it.
    Again {
        all: bool,
    },
    Cancel,
}

/// Why a job failed, once asked for.
enum Log {
    Loading,
    /// GitHub gives it when the whole run is over.
    Later,
    Ready(SharedString),
    Failed(ForgeError),
}

pub struct RunPanel {
    repo: PathBuf,
    forge: Option<Forge>,
    run: Option<Run>,
    jobs: Option<Rc<Vec<Job>>>,
    error: Option<ForgeError>,
    /// Jobs the person folded or unfolded, against the usual.
    flipped: HashSet<u64>,
    logs: HashMap<u64, Log>,
    generation: u64,
    scroll: ScrollHandle,
    pub busy: bool,
}

impl EventEmitter<RunEvent> for RunPanel {}

/// Color, icon and message id of a state.
pub fn run_look(state: RunState, cx: &App) -> (Hsla, IconName, &'static str) {
    let theme = cx.theme();
    match state {
        RunState::Queued => (theme.muted_foreground, IconName::Loader, "run-queued"),
        RunState::Running => (theme.warning, IconName::LoaderCircle, "run-running"),
        RunState::Passed => (theme.success, IconName::CircleCheck, "run-passed"),
        RunState::Failed => (theme.danger, IconName::CircleX, "run-failed"),
        RunState::Cancelled => (theme.warning, IconName::TriangleAlert, "run-cancelled"),
        RunState::Skipped => (theme.muted_foreground, IconName::Minus, "run-skipped"),
    }
}

/// A length of time: `45 s`, `3 min 20 s`, `1 h 5 min`.
pub fn span(seconds: u64) -> String {
    match seconds {
        0..60 => format!("{seconds} s"),
        60..3_600 => format!("{} min {} s", seconds / 60, seconds % 60),
        _ => format!("{} h {} min", seconds / 3_600, seconds % 3_600 / 60),
    }
}

/// How long something took, or has been going.
pub fn took(state: RunState, started: u64, ended: u64) -> Option<String> {
    let end = match state {
        RunState::Running => now(),
        RunState::Queued | RunState::Skipped => return None,
        _ => ended,
    };
    (started > 0 && end >= started).then(|| span(end - started))
}

/// What started the run, in words.
fn event_id(event: &str) -> &'static str {
    match event {
        "push" => "run-by-push",
        "pull_request" | "pull_request_target" => "run-by-pr",
        "schedule" => "run-by-schedule",
        "workflow_dispatch" => "run-by-hand",
        _ => "run-by-other",
    }
}

impl RunPanel {
    pub fn new(repo: PathBuf) -> Self {
        Self {
            repo,
            forge: None,
            run: None,
            jobs: None,
            error: None,
            flipped: HashSet::new(),
            logs: HashMap::new(),
            generation: 0,
            scroll: ScrollHandle::new(),
            busy: false,
        }
    }

    pub fn run(&self) -> Option<&Run> {
        self.run.as_ref()
    }

    /// Shows a run and reads its jobs. The same one again keeps what is on
    /// screen until the news arrive.
    pub fn show(&mut self, forge: Forge, run: Run, cx: &mut Context<Self>) {
        let id = run.id;
        if self.run.as_ref().is_none_or(|r| r.id != id) {
            self.jobs = None;
            self.flipped.clear();
            self.logs.clear();
            self.scroll.set_offset(point(px(0.0), px(0.0)));
        }
        self.error = None;
        self.forge = Some(forge.clone());
        self.run = Some(run);
        self.generation += 1;
        let generation = self.generation;
        let repo = self.repo.clone();
        let read = cx
            .background_executor()
            .spawn(async move { forge::run_detail(&forge, &repo, id) });
        cx.spawn(async move |this, cx| {
            let result = read.await;
            this.update(cx, |this, cx| {
                if this.generation != generation {
                    return;
                }
                match result {
                    Ok((run, jobs)) => {
                        if run.state.active() {
                            // Running again: what was written before is old.
                            this.logs.clear();
                        }
                        this.run = Some(run);
                        this.jobs = Some(Rc::new(jobs));
                        cx.emit(RunEvent::Read);
                    }
                    // Offline for a moment: what was read stays.
                    Err(_) if this.jobs.is_some() => {}
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        if let (Some(forge), Some(run)) = (self.forge.clone(), self.run.clone()) {
            self.show(forge, run, cx);
        }
    }

    /// Reads why a job failed.
    fn read_log(&mut self, job: u64, cx: &mut Context<Self>) {
        let Some(forge) = self.forge.clone() else {
            return;
        };
        self.logs.insert(job, Log::Loading);
        let repo = self.repo.clone();
        let read = cx
            .background_executor()
            .spawn(async move { forge::failed_log(&forge, &repo, job) });
        cx.spawn(async move |this, cx| {
            let result = read.await;
            this.update(cx, |this, cx| {
                if let Some(log) = this.logs.get_mut(&job) {
                    *log = match result {
                        Ok(Some(text)) => Log::Ready(text.into()),
                        Ok(None) => Log::Later,
                        Err(e) => Log::Failed(e),
                    };
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn render_top(&self, run: &Run, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme();
        let (muted_fg, muted, fg) = (theme.muted_foreground, theme.muted, theme.foreground);
        let mono = theme.mono_font_family.clone();
        let (color, icon, id) = run_look(run.state, cx);
        let when = match run.state {
            RunState::Running => took(run.state, run.started, 0),
            _ => Some(i18n(cx).ago(run.updated)),
        };
        let mut facts = vec![t(cx, event_id(&run.event))];
        facts.extend(when);
        if !run.state.active() {
            facts.extend(took(run.state, run.started, run.updated));
        }
        let (url, commit) = (run.url.clone(), run.commit.clone());
        let short = commit.get(..7).unwrap_or(&commit).to_string();
        let button = |id: &'static str, label: &str| {
            Button::new(id)
                .small()
                .label(t(cx, label))
                .disabled(self.busy)
        };
        let failed = matches!(run.state, RunState::Failed | RunState::Cancelled);
        v_flex()
            .flex_none()
            .px_4()
            .pt_3()
            .pb_3()
            .gap_2()
            .child(
                h_flex()
                    .items_start()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_base()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(fg)
                            .child(run.workflow.clone()),
                    )
                    .child(
                        Button::new("close-run")
                            .ghost()
                            .xsmall()
                            .icon(IconName::Close)
                            .tooltip(t(cx, "close-panel"))
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(RunEvent::Close))),
                    ),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(muted_fg)
                    .child(run.title.clone()),
            )
            .child(
                h_flex()
                    .gap_2()
                    .flex_wrap()
                    .text_xs()
                    .text_color(muted_fg)
                    .child(chip(color, Some(icon), t(cx, id)))
                    .child(facts.join(" · ")),
            )
            .child(
                h_flex()
                    .gap_2()
                    .text_xs()
                    .child(
                        div()
                            .px_1p5()
                            .rounded_sm()
                            .bg(muted)
                            .font_family(mono)
                            .text_color(fg)
                            .truncate()
                            .child(run.branch.clone()),
                    )
                    .child(
                        Button::new("run-commit")
                            .link()
                            .xsmall()
                            .label(short)
                            .tooltip(t(cx, "run-commit-tip"))
                            .on_click(cx.listener(move |_, _, _, cx| {
                                cx.emit(RunEvent::Reveal(commit.clone()))
                            })),
                    ),
            )
            .child(
                h_flex()
                    .gap_2()
                    .flex_wrap()
                    .when(failed, |d| {
                        d.child(
                            button("run-again", "run-again")
                                .primary()
                                .icon(Icon::new(crate::icons::RELOAD))
                                .on_click(cx.listener(|_, _, _, cx| {
                                    cx.emit(RunEvent::Again { all: false })
                                })),
                        )
                    })
                    .when(!run.state.active(), |d| {
                        d.child(button("run-again-all", "run-again-all").outline().on_click(
                            cx.listener(|_, _, _, cx| cx.emit(RunEvent::Again { all: true })),
                        ))
                    })
                    .when(run.state.active(), |d| {
                        d.child(
                            button("run-cancel", "run-cancel")
                                .outline()
                                .icon(IconName::Close)
                                .on_click(cx.listener(|_, _, _, cx| cx.emit(RunEvent::Cancel))),
                        )
                    })
                    .when(!url.is_empty(), |d| {
                        d.child(
                            Button::new("run-open")
                                .small()
                                .ghost()
                                .icon(IconName::ExternalLink)
                                .tooltip(t(cx, "pr-open-browser"))
                                .on_click(move |_, _, cx| cx.open_url(&url)),
                        )
                    }),
            )
    }

    fn render_job(&self, job: &Job, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme();
        let (muted_fg, hover) = (theme.muted_foreground, theme.list_hover);
        let id = job.id;
        let usual = matches!(job.state, RunState::Failed | RunState::Running);
        let open = usual != self.flipped.contains(&id);
        let (color, icon, label) = run_look(job.state, cx);
        let time = took(job.state, job.started, job.ended).unwrap_or_else(|| t(cx, label));
        let url = job.url.clone();
        let steps = job.steps.iter().filter(|_| open).map(|s| {
            let (color, icon, _) = run_look(s.state, cx);
            h_flex()
                .pl(px(44.0))
                .pr_4()
                .h(px(24.0))
                .gap_2()
                .text_xs()
                .when(s.state == RunState::Skipped, |d| d.text_color(muted_fg))
                .child(Icon::new(icon).xsmall().text_color(color))
                .child(div().flex_1().min_w_0().truncate().child(s.name.clone()))
                .children(
                    took(s.state, s.started, s.ended)
                        .map(|time| div().flex_none().text_color(muted_fg).child(time)),
                )
        });
        let steps: Vec<Div> = steps.collect();
        v_flex()
            .child(
                h_flex()
                    .id(("run-job", id))
                    .px_4()
                    .h(px(30.0))
                    .gap_2()
                    .text_sm()
                    .cursor_pointer()
                    .hover(move |s| s.bg(hover))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !this.flipped.remove(&id) {
                            this.flipped.insert(id);
                        }
                        cx.notify();
                    }))
                    .child(
                        Icon::new(match open {
                            true => IconName::ChevronDown,
                            false => IconName::ChevronRight,
                        })
                        .xsmall()
                        .text_color(muted_fg),
                    )
                    .child(Icon::new(icon).small().text_color(color))
                    .child(div().flex_1().min_w_0().truncate().child(job.name.clone()))
                    .child(div().flex_none().text_xs().text_color(muted_fg).child(time))
                    .when(!url.is_empty(), |d| {
                        d.child(
                            Button::new(("run-job-open", id))
                                .ghost()
                                .xsmall()
                                .icon(IconName::ExternalLink)
                                .tooltip(t(cx, "pr-open-browser"))
                                .on_click(move |_, _, cx| {
                                    cx.stop_propagation();
                                    cx.open_url(&url)
                                }),
                        )
                    }),
            )
            .children(steps)
            .when(open && job.state == RunState::Failed, |d| {
                d.child(self.render_log(id, cx))
            })
    }

    fn render_log(&self, job: u64, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme();
        let (muted_fg, border, danger) = (theme.muted_foreground, theme.border, theme.danger);
        let place = div().pl(px(44.0)).pr_4().py_1().text_xs();
        match self.logs.get(&job) {
            None => place.flex().child(
                Button::new(("run-log", job))
                    .outline()
                    .xsmall()
                    .label(t(cx, "run-log"))
                    .on_click(cx.listener(move |this, _, _, cx| this.read_log(job, cx))),
            ),
            Some(Log::Loading) => place.child(crate::skeletons::lines(4)),
            Some(Log::Later) => place.text_color(muted_fg).child(t(cx, "run-log-later")),
            Some(Log::Failed(e)) => place.text_color(danger).child(forge_problem_text(e, cx)),
            Some(Log::Ready(text)) => {
                let copy = text.to_string();
                place.child(
                    v_flex()
                        .gap_1()
                        .p_2()
                        .rounded_md()
                        .border_1()
                        .border_color(border)
                        .bg(crate::glass::reading(theme.sidebar, cx))
                        .font_family(theme.mono_font_family.clone())
                        .children(
                            text.lines()
                                .map(|l| div().min_h(px(14.0)).child(l.to_string())),
                        )
                        .child(
                            h_flex().justify_end().child(
                                Button::new(("run-log-copy", job))
                                    .ghost()
                                    .xsmall()
                                    .icon(IconName::Copy)
                                    .label(t(cx, "ai-copy"))
                                    .on_click(move |_, _, cx| {
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            copy.clone(),
                                        ))
                                    }),
                            ),
                        ),
                )
            }
        }
    }
}

impl Render for RunPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let (bg, border, muted_fg, danger) = (
            theme.background,
            theme.border,
            theme.muted_foreground,
            theme.danger,
        );
        let mut panel = v_flex().size_full().bg(crate::glass::surface(bg, cx));
        if let Some(run) = &self.run {
            panel = panel.child(self.render_top(run, cx));
        }
        if let Some(e) = &self.error {
            let text = forge_problem_text(e, cx);
            return panel.child(div().px_4().text_sm().text_color(danger).child(text));
        }
        let Some(jobs) = self.jobs.clone() else {
            return panel.child(crate::skeletons::lines(6));
        };
        let done = jobs.iter().filter(|j| !j.state.active()).count();
        let count = ta(
            cx,
            "run-jobs",
            [("n", done.into()), ("count", jobs.len().into())],
        );
        let rows: Vec<Div> = jobs.iter().map(|j| self.render_job(j, cx)).collect();
        panel
            .child(
                div()
                    .flex_none()
                    .px_4()
                    .pt_2()
                    .border_t_1()
                    .border_color(border)
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(muted_fg)
                    .child(count),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(
                        div()
                            .id("run-jobs")
                            .size_full()
                            .overflow_y_scroll()
                            .track_scroll(&self.scroll)
                            .py_1()
                            .children(rows),
                    )
                    .smooth_scrollbar(&self.scroll),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::span;

    #[test]
    fn lengths_of_time() {
        assert_eq!(span(45), "45 s");
        assert_eq!(span(200), "3 min 20 s");
        assert_eq!(span(3_900), "1 h 5 min");
    }
}
