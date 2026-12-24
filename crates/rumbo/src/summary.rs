//! Summary of a project, or of the repositories opened without one: a row
//! per repository with its plain-language status.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, IconName, Sizable as _, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use gpui_kit::component::spinner::Spinner;
use rumbo_core::RepoSummary;
use rumbo_core::forge::RemoteUrl;
use rumbo_core::sync::FetchOutcome;

use crate::open_in;
use crate::smooth::SmoothScroll as _;
use crate::state::{display_path, settings, t, ta};
use crate::theme::{base_blue, pending};

enum RowState {
    Loading,
    Ready(RepoSummary),
    Failed(String),
}

/// Width of the column with a row's buttons.
const ACTIONS_WIDTH: f32 = 92.0;

/// Repositories fetched at the same time, at most.
const PARALLEL_FETCHES: usize = 4;

/// Where "Fetch all" is for one repository.
enum FetchState {
    Waiting,
    Running,
    Done(FetchOutcome),
    Failed(String),
}

/// What a summary asks of the window.
pub enum SummaryEvent {
    /// A repository row was clicked.
    Open(PathBuf),
    /// "Remove from the list" on a loose repository.
    Remove(PathBuf),
    /// "Close": the group and all its tabs.
    Close,
}

pub struct SummaryView {
    /// Index into the saved projects; `None` for the repositories opened
    /// without a project (listed in `loose`).
    pub project: Option<usize>,
    loose: Vec<PathBuf>,
    rows: Vec<(PathBuf, RowState)>,
    /// "Fetch all" results, by row.
    fetches: Vec<Option<FetchState>>,
    /// Rows still to fetch.
    queue: VecDeque<usize>,
    running: usize,
    scroll: ScrollHandle,
    /// Where each repository lives on the web.
    homes: HashMap<PathBuf, RemoteUrl>,
    /// The pictures of their GitHub owners, by name, once asked for; `None`
    /// without one.
    pictures: HashMap<String, Option<PathBuf>>,
}

impl EventEmitter<SummaryEvent> for SummaryView {}

impl SummaryView {
    pub fn new(project: Option<usize>, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            project,
            loose: Vec::new(),
            rows: Vec::new(),
            fetches: Vec::new(),
            queue: VecDeque::new(),
            running: 0,
            scroll: ScrollHandle::new(),
            homes: HashMap::new(),
            pictures: HashMap::new(),
        };
        this.reload(cx);
        this
    }

    pub fn name(&self, cx: &App) -> String {
        match self.project {
            Some(p) => settings(cx)
                .projects
                .get(p)
                .map(|p| p.name.clone())
                .unwrap_or_default(),
            None => t(cx, "no-project"),
        }
    }

    /// The repositories listed, in order.
    pub fn repos(&self, cx: &App) -> Vec<PathBuf> {
        match self.project {
            Some(p) => settings(cx)
                .projects
                .get(p)
                .map(|p| p.repos.clone())
                .unwrap_or_default(),
            None => self.loose.clone(),
        }
    }

    /// Adds a loose repository to the end of the list.
    pub fn add_loose(&mut self, repo: &Path, cx: &mut Context<Self>) {
        if self.project.is_none() && !self.loose.iter().any(|r| r == repo) {
            self.loose.push(repo.to_path_buf());
            self.reload(cx);
        }
    }

    /// Lists these loose repositories.
    pub fn set_loose(&mut self, repos: Vec<PathBuf>, cx: &mut Context<Self>) {
        if self.project.is_none() && self.loose != repos {
            self.loose = repos;
            self.reload(cx);
        }
    }

    /// Takes a loose repository out of the list.
    pub fn remove_loose(&mut self, repo: &Path, cx: &mut Context<Self>) {
        if let Some(i) = self.loose.iter().position(|r| r == repo) {
            self.loose.remove(i);
            self.reload(cx);
        }
    }

    pub fn reload(&mut self, cx: &mut Context<Self>) {
        let repos = self.repos(cx);
        if self.running == 0 {
            self.fetches = repos.iter().map(|_| None).collect();
        }
        self.rows = repos
            .iter()
            .map(|r| (r.clone(), RowState::Loading))
            .collect();
        for i in 0..repos.len() {
            self.reload_row(i, cx);
        }
        self.load_homes(repos, cx);
        cx.notify();
    }

    /// Finds where the repositories live, then the pictures of the owners
    /// not seen yet (only when the person is connected to GitHub).
    fn load_homes(&mut self, repos: Vec<PathBuf>, cx: &mut Context<Self>) {
        let task = cx.background_executor().spawn(async move {
            crate::editors::find();
            repos
                .into_iter()
                .filter_map(|r| open_in::home_of(&r).map(|h| (r, h)))
                .collect::<HashMap<_, _>>()
        });
        cx.spawn(async move |this, cx| {
            let homes = task.await;
            let Ok((owners, connection)) = this.update(cx, |this, cx| {
                let owners: HashSet<String> = homes
                    .values()
                    .filter_map(open_in::github_owner)
                    .filter(|o| !this.pictures.contains_key(o))
                    .collect();
                for o in &owners {
                    this.pictures.insert(o.clone(), None);
                }
                this.homes = homes;
                cx.notify();
                let connection =
                    (!owners.is_empty()).then(|| crate::github_picker::github_connection(cx));
                (owners, connection)
            }) else {
                return;
            };
            let Some(connection) = connection else { return };
            if connection.await.accounts.is_empty() {
                return;
            }
            let found = cx
                .background_executor()
                .spawn(async move {
                    owners
                        .into_iter()
                        .map(|o| {
                            let file = rumbo_core::avatars::owner_avatar(&o)
                                .and_then(|url| rumbo_core::avatars::cached(&url));
                            (o, file)
                        })
                        .collect::<Vec<_>>()
                })
                .await;
            this.update(cx, |this, cx| {
                this.pictures.extend(found);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Reads one row's status again.
    fn reload_row(&mut self, i: usize, cx: &mut Context<Self>) {
        let Some(path) = self.rows.get(i).map(|r| r.0.clone()) else {
            return;
        };
        {
            {
                cx.spawn(async move |this, cx| {
                    let p = path.clone();
                    let result = cx
                        .background_executor()
                        .spawn(async move { rumbo_core::read::summary(&p) })
                        .await;
                    this.update(cx, |this, cx| {
                        if let Some(row) = this.rows.get_mut(i)
                            && row.0 == path
                        {
                            row.1 = match result {
                                Ok(s) => RowState::Ready(s),
                                Err(e) => RowState::Failed(e.to_string()),
                            };
                            cx.notify();
                        }
                    })
                    .ok();
                })
                .detach();
            }
        }
    }

    /// Fetches every repository of the project, a few at a time.
    fn fetch_all(&mut self, cx: &mut Context<Self>) {
        if self.running > 0 || !self.queue.is_empty() {
            return;
        }
        self.fetches = self
            .rows
            .iter()
            .map(|_| Some(FetchState::Waiting))
            .collect();
        self.queue = (0..self.rows.len()).collect();
        while self.running < PARALLEL_FETCHES && self.start_next(cx) {}
        cx.notify();
    }

    fn start_next(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(i) = self.queue.pop_front() else {
            return false;
        };
        let Some(path) = self.rows.get(i).map(|r| r.0.clone()) else {
            return false;
        };
        self.running += 1;
        if let Some(f) = self.fetches.get_mut(i) {
            *f = Some(FetchState::Running);
        }
        let logins = settings(cx).github_accounts.clone();
        cx.spawn(async move |this, cx| {
            let p = path.clone();
            let result = cx
                .background_executor()
                .spawn(async move { rumbo_core::sync::fetch(&p, &logins, &|_| {}) })
                .await;
            this.update(cx, |this, cx| {
                this.running -= 1;
                if this.rows.get(i).is_some_and(|r| r.0 == path) {
                    let state = match result {
                        Ok(out) => FetchState::Done(out),
                        Err(e) => FetchState::Failed(t(cx, problem_key(&e))),
                    };
                    if let Some(f) = this.fetches.get_mut(i) {
                        *f = Some(state);
                    }
                    this.reload_row(i, cx);
                }
                this.start_next(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
        true
    }

    fn fetching(&self) -> bool {
        self.running > 0 || !self.queue.is_empty()
    }
}

/// A short plain-words reason for a failed fetch.
fn problem_key(e: &rumbo_core::Error) -> &'static str {
    use rumbo_core::problem::{Problem, of};
    match of(e) {
        Problem::NoRemote => "fetch-row-no-remote",
        Problem::AuthFailed | Problem::SshFailed => "fetch-row-auth",
        Problem::Network => "fetch-row-network",
        Problem::RemoteNotFound => "fetch-row-not-found",
        _ => "fetch-row-failed",
    }
}

impl Render for SummaryView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let dark = theme.is_dark();
        let (bg, fg, muted_fg, border, hover, danger) = (
            theme.background,
            theme.foreground,
            theme.muted_foreground,
            theme.border,
            theme.list_hover,
            theme.danger,
        );
        let name = self.name(cx);
        let loose = self.project.is_none();
        let root = self
            .project
            .and_then(|p| settings(cx).projects.get(p).and_then(|p| p.root.clone()));
        let col = |w: f32| div().flex_none().w(px(w)).truncate();
        let header = h_flex()
            .px_4()
            .py_2()
            .text_xs()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(muted_fg)
            .border_b_1()
            .border_color(border)
            .child(div().flex_1().child(t(cx, "summary-repo")))
            .child(col(180.0).child(t(cx, "summary-branch")))
            .child(col(190.0).child(t(cx, "summary-base")))
            .child(col(170.0).child(t(cx, "summary-remote")))
            .child(col(110.0).child(t(cx, "summary-changes")))
            .child(col(ACTIONS_WIDTH));
        let rows = self.rows.iter().enumerate().map(|(i, (path, state))| {
            let repo_name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let open = path.clone();
            let gone = path.clone();
            // The row's buttons keep their press from opening the repository.
            let actions = h_flex()
                .flex_none()
                .w(px(ACTIONS_WIDTH))
                .justify_end()
                .gap_0p5()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(open_in::editor(("summary-editor", i), path, cx).ghost())
                .child(
                    open_in::terminal(("summary-terminal", i), path, t(cx, "open-terminal-repo"))
                        .ghost(),
                )
                .when(loose, |d| {
                    d.child(
                        Button::new(("summary-remove", i))
                            .small()
                            .ghost()
                            .icon(IconName::Close)
                            .tooltip(t(cx, "summary-remove"))
                            .on_click(cx.listener(move |_, _, _, cx| {
                                cx.emit(SummaryEvent::Remove(gone.clone()))
                            })),
                    )
                });
            let fetch_line = match self.fetches.get(i).and_then(|f| f.as_ref()) {
                None => None,
                Some(FetchState::Waiting) => Some((t(cx, "fetch-row-waiting"), muted_fg, false)),
                Some(FetchState::Running) => Some((t(cx, "busy-fetch"), muted_fg, true)),
                Some(FetchState::Done(out)) if out.updated == 0 && out.removed == 0 => {
                    Some((t(cx, "fetch-row-nothing"), muted_fg, false))
                }
                Some(FetchState::Done(out)) => Some((
                    ta(cx, "fetch-row-done", [("count", out.updated.into())]),
                    base_blue(dark),
                    false,
                )),
                Some(FetchState::Failed(e)) => Some((e.clone(), danger, false)),
            };
            // Without a page, a folder: the names line up all the same.
            let home = match self.homes.get(path) {
                Some(h) => {
                    let picture = open_in::github_owner(h)
                        .and_then(|o| self.pictures.get(&o).cloned().flatten());
                    open_in::home(("summary-home", i), h, picture, cx)
                }
                None => h_flex()
                    .size(px(26.0))
                    .justify_center()
                    .child(Icon::new(IconName::Folder).small().text_color(muted_fg))
                    .into_any_element(),
            };
            let home = div().flex_none().mr_3().child(home);
            let row = h_flex()
                .id(("summary-row", i))
                .px_4()
                .py_2p5()
                .text_sm()
                .border_b_1()
                .border_color(border.opacity(0.6))
                .cursor_pointer()
                .hover(move |s| s.bg(hover))
                .on_click(cx.listener(move |_, _, _, cx| cx.emit(SummaryEvent::Open(open.clone()))))
                .child(home)
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .child(div().font_weight(FontWeight::MEDIUM).child(repo_name))
                        .child(
                            div()
                                .text_xs()
                                .text_color(muted_fg)
                                .truncate()
                                .child(display_path(path)),
                        )
                        .when_some(fetch_line, |d, (text, color, spin)| {
                            d.child(
                                h_flex()
                                    .gap_1()
                                    .text_xs()
                                    .text_color(color)
                                    .when(spin, |d| d.child(Spinner::new().xsmall()))
                                    .child(text),
                            )
                        }),
                );
            let row = match state {
                RowState::Loading => row
                    .child(col(180.0).child(crate::skeletons::bar(90.0)))
                    .child(col(190.0).child(crate::skeletons::bar(120.0)))
                    .child(col(170.0).child(crate::skeletons::bar(110.0)))
                    .child(col(110.0).child(crate::skeletons::bar(24.0))),
                RowState::Failed(e) => row.child(col(650.0).text_color(danger).child(e.clone())),
                RowState::Ready(s) => {
                    let on_base = s.base_branch.is_some() && s.base_branch == s.current_branch;
                    let base = if on_base {
                        t(cx, "summary-on-base")
                    } else if s.base_branch.is_none() {
                        "—".to_string()
                    } else {
                        ta(
                            cx,
                            "summary-ahead-behind",
                            [("ahead", s.ahead.into()), ("behind", s.behind.into())],
                        )
                    };
                    let remote = match (s.unpushed, s.unpulled) {
                        (Some(up), Some(down)) => ta(
                            cx,
                            "status-sync",
                            [("push", up.into()), ("pull", down.into())],
                        ),
                        _ => t(cx, "status-no-upstream"),
                    };
                    let changes = match s.changed_files {
                        0 => "—".to_string(),
                        n => n.to_string(),
                    };
                    row.child(
                        col(180.0)
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(div().flex_none().size_2().rounded_full().bg(if on_base {
                                base_blue(dark)
                            } else {
                                muted_fg
                            }))
                            .child(
                                s.current_branch
                                    .clone()
                                    .unwrap_or_else(|| t(cx, "detached")),
                            ),
                    )
                    .child(col(190.0).text_color(muted_fg).child(base))
                    .child(col(170.0).text_color(muted_fg).child(remote))
                    .child(
                        col(110.0)
                            .when(s.changed_files > 0, |d| {
                                d.text_color(pending(dark)).font_weight(FontWeight::MEDIUM)
                            })
                            .when(s.changed_files == 0, |d| d.text_color(muted_fg))
                            .child(changes),
                    )
                }
            };
            row.child(actions)
        });
        let empty = self.rows.is_empty().then(|| {
            div()
                .px_4()
                .py_6()
                .text_sm()
                .text_color(muted_fg)
                .child(t(cx, "summary-empty"))
        });
        // The title stays put; only the table's rows scroll, under its
        // header, with their own scrollbar.
        v_flex()
            .id("summary")
            .size_full()
            .bg(crate::glass::surface(bg, cx))
            .text_color(fg)
            .child(
                h_flex()
                    .flex_none()
                    .px_4()
                    .pt_5()
                    .pb_3()
                    .gap_3()
                    .child(
                        v_flex()
                            .flex_1()
                            .child(div().text_xl().font_weight(FontWeight::BOLD).child(name))
                            .child(
                                div().text_xs().text_color(muted_fg).child(
                                    root.as_ref().map(|r| display_path(r)).unwrap_or_default(),
                                ),
                            ),
                    )
                    .child(
                        // The group's actions, all alike (icon and label);
                        // closing stands apart, after a line.
                        h_flex()
                            .flex_none()
                            .gap_2()
                            .children(root.as_ref().map(|root| {
                                h_flex()
                                    .gap_0p5()
                                    .child(
                                        open_in::editor("summary-editor-root", root, cx)
                                            .outline()
                                            .label(t(cx, "summary-editor")),
                                    )
                                    .children(open_in::editor_menu(
                                        "summary-choose-editor",
                                        root,
                                        |b| b.small().outline(),
                                        cx,
                                    ))
                            }))
                            .children(root.as_ref().map(|root| {
                                open_in::terminal(
                                    "summary-terminal-root",
                                    root,
                                    t(cx, "open-terminal-folder"),
                                )
                                .outline()
                                .label(t(cx, "summary-terminal"))
                            }))
                            // The folder's Jira board, or choosing its Jira.
                            .children(
                                root.as_ref()
                                    .filter(|_| !settings(cx).jira_accounts.is_empty())
                                    .map(|root| {
                                        let linked = settings(cx).jira_link(root).is_some();
                                        Button::new("summary-board")
                                            .small()
                                            .outline()
                                            .icon(crate::icons::TASKS)
                                            .label(t(
                                                cx,
                                                if linked { "board" } else { "jira-link-choose" },
                                            ))
                                            .on_click(|_, window, cx| {
                                                window.dispatch_action(
                                                    Box::new(crate::actions::ShowBoard),
                                                    cx,
                                                )
                                            })
                                    }),
                            )
                            .child(
                                Button::new("refresh-summary")
                                    .small()
                                    .outline()
                                    .icon(crate::icons::RELOAD)
                                    .label(t(cx, "summary-reload"))
                                    .tooltip(t(cx, "summary-reload-tip"))
                                    .on_click(cx.listener(|this, _, _, cx| this.reload(cx))),
                            )
                            .child(
                                Button::new("fetch-all")
                                    .small()
                                    .outline()
                                    .icon(crate::icons::FETCH)
                                    .label(t(cx, "fetch-all"))
                                    .tooltip(t(cx, "fetch-all-tip"))
                                    .loading(self.fetching())
                                    .disabled(self.fetching() || self.rows.is_empty())
                                    .on_click(cx.listener(|this, _, _, cx| this.fetch_all(cx))),
                            )
                            .child(div().w(px(1.0)).h(px(18.0)).mx_1().bg(border))
                            .child(
                                Button::new("close-group")
                                    .small()
                                    .ghost()
                                    .icon(IconName::Close)
                                    .label(t(cx, "summary-close"))
                                    .tooltip(t(
                                        cx,
                                        if loose {
                                            "summary-close-loose-tip"
                                        } else {
                                            "summary-close-tip"
                                        },
                                    ))
                                    .on_click(
                                        cx.listener(|_, _, _, cx| cx.emit(SummaryEvent::Close)),
                                    ),
                            ),
                    ),
            )
            .child(
                // As tall as its rows, up to the bottom of the window.
                v_flex()
                    .flex_initial()
                    .min_h_0()
                    .mx_4()
                    .mb_4()
                    .rounded_lg()
                    .border_1()
                    .border_color(border)
                    .overflow_hidden()
                    .child(div().flex_none().child(header))
                    .child(
                        div()
                            .relative()
                            .flex_initial()
                            .min_h_0()
                            .flex()
                            .flex_col()
                            .child(
                                v_flex()
                                    .id("summary-rows")
                                    .flex_initial()
                                    .min_h_0()
                                    .overflow_y_scroll()
                                    .track_scroll(&self.scroll)
                                    .child(v_flex().flex_none().children(rows).children(empty)),
                            )
                            .smooth_scrollbar(&self.scroll),
                    ),
            )
    }
}
