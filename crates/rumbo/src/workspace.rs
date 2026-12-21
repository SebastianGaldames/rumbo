//! The window: a top bar with the project selector and repository tabs, and
//! the active tab below it.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, IconName, Selectable as _, Sizable as _, Theme,
    ThemeMode, TitleBar, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use rumbo_config::{Project, ThemeChoice};
use rumbo_i18n::{I18n, Lang};

use crate::actions::*;
use crate::app_page::{AppPage, AppPageEvent, Section};
use crate::repo_new::Kind;
use crate::repo_view::RepoView;
use crate::start::{StartEvent, StartView};
use crate::state::{Strings, now, settings, t, update_settings};
use crate::summary::{OpenRepo, SummaryView};
use crate::theme::base_blue;

/// `t` under another name: `close_tab` has a local `t`.
fn t_(cx: &App, id: &str) -> String {
    t(cx, id)
}

/// Keeps a control of the title bar clickable. The title bar marks its whole
/// strip as the window's drag area; on Windows a press over that area is a
/// press on the system caption, and the window-move loop that follows eats
/// the release, so the click never happens. Occluding the strip under the
/// control makes the system see the app's own area there, and stopping the
/// press keeps it from starting a window move on the other systems.
fn keep_clicks<E: InteractiveElement>(element: E) -> E {
    element
        .occlude()
        .on_mouse_down(MouseButton::Left, |_, window, cx| {
            window.prevent_default();
            cx.stop_propagation();
        })
}

/// [`keep_clicks`] for an element that is not interactive itself (a button).
fn no_drag(child: impl IntoElement) -> Div {
    keep_clicks(div().flex_none().child(child))
}

#[derive(Clone)]
enum Tab {
    Start,
    Summary(Entity<SummaryView>),
    Repo(Entity<RepoView>),
}

struct Group {
    /// Index into the saved projects; `None` is the "No project" group.
    project: Option<usize>,
    tabs: Vec<Tab>,
    active: usize,
}

pub struct Workspace {
    focus: FocusHandle,
    theme: ThemeChoice,
    groups: Vec<Group>,
    active: usize,
    start: Entity<StartView>,
    /// The tabs scroll sideways when they do not fit.
    tabs_scroll: ScrollHandle,
    /// The tabs did not fit on the last frame (the arrows show).
    tabs_overflow: bool,
    /// The app page (accounts, settings, about) over the tabs' content.
    app_page: Option<(Entity<AppPage>, Subscription)>,
    _subscriptions: Vec<Subscription>,
}

/// How far an arrow moves the tabs.
const TABS_STEP: f32 = 240.0;

pub fn apply_theme(theme: ThemeChoice, window: &mut Window, cx: &mut App) {
    match theme {
        ThemeChoice::System => Theme::sync_system_appearance(Some(window), cx),
        ThemeChoice::Light => Theme::change(ThemeMode::Light, Some(window), cx),
        ThemeChoice::Dark => Theme::change(ThemeMode::Dark, Some(window), cx),
    }
}

impl Workspace {
    pub fn new(
        theme: ThemeChoice,
        open: Option<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let appearance = cx.observe_window_appearance(window, |this, window, cx| {
            if this.theme == ThemeChoice::System {
                Theme::sync_system_appearance(Some(window), cx);
            }
        });
        let start = cx.new(StartView::new);
        let start_events =
            cx.subscribe_in(&start, window, |this, _, event, window, cx| match event {
                StartEvent::PickFolder => this.pick_folder(window, cx),
                StartEvent::Clone => this.new_repo(Kind::Clone, window, cx),
                StartEvent::Create => this.new_repo(Kind::Create, window, cx),
                StartEvent::OpenPath(p) => this.open_path(p.clone(), window, cx),
                StartEvent::OpenProject(i) => this.open_project(*i, window, cx),
            });
        apply_theme(theme, window, cx);
        let mut this = Self {
            focus: cx.focus_handle(),
            theme,
            groups: Vec::new(),
            active: 0,
            start,
            tabs_scroll: ScrollHandle::new(),
            tabs_overflow: false,
            app_page: None,
            _subscriptions: vec![appearance, start_events],
        };
        window.focus(&this.focus, cx);
        if let Some(path) = open {
            this.open_path(path, window, cx);
        }
        this
    }

    fn set_notice(&mut self, notice: Option<String>, cx: &mut Context<Self>) {
        self.start.update(cx, |s, cx| {
            s.notice = notice;
            cx.notify();
        });
    }

    /// Opens the app page on `section`, or shows that section if it is open.
    pub fn open_app_page(&mut self, section: Section, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((page, _)) = &self.app_page {
            page.update(cx, |p, cx| {
                p.show(section, window, cx);
                p.focus(window, cx);
            });
            return;
        }
        let weak = cx.entity().downgrade();
        let page = cx.new(|cx| AppPage::new(section, weak, window, cx));
        let sub = cx.subscribe_in(&page, window, |this, _, e, window, cx| match e {
            AppPageEvent::Close => this.close_app_page(window, cx),
            AppPageEvent::OpenFolder => this.pick_folder(window, cx),
        });
        page.update(cx, |p, cx| p.focus(window, cx));
        self.app_page = Some((page, sub));
        cx.notify();
    }

    /// Closes the app page and goes back to the tab that was showing.
    fn close_app_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.app_page.take().is_none() {
            return;
        }
        match self.groups.get(self.active).map(|g| g.active) {
            Some(t) => {
                let g = self.active;
                self.activate(g, t, window, cx);
            }
            None => {
                window.focus(&self.focus, cx);
                cx.notify();
            }
        }
    }

    fn toggle_app_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.app_page.is_some() {
            self.close_app_page(window, cx);
        } else {
            self.open_app_page(Section::Accounts, window, cx);
        }
    }

    fn pick_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: None,
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(p) = paths.into_iter().next()
            {
                this.update_in(cx, |this, window, cx| this.open_path(p, window, cx))
                    .ok();
            }
        })
        .detach();
    }

    /// Opens a repository, or a folder of repositories as a project.
    pub fn open_path(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.app_page = None;
        let path = std::path::absolute(&path).unwrap_or(path);
        if let Ok(repo) = rumbo_core::read::open(&path) {
            let root = rumbo_core::read::root(&repo);
            self.set_notice(None, cx);
            self.open_repo(root, window, cx);
            return;
        }
        let repos = rumbo_core::scan::find_repos(&path);
        if repos.is_empty() {
            self.show_start(window, cx);
            self.set_notice(Some(t(cx, "no-repos-found")), cx);
            return;
        }
        self.set_notice(None, cx);
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string());
        let mut index = 0;
        update_settings(cx, |s| {
            index = s.upsert_project(Project {
                name,
                root: Some(path.clone()),
                repos,
                last_opened: now(),
            });
        });
        // A project read again may have new repositories: reopen its group.
        if let Some(g) = self.groups.iter().position(|g| g.project == Some(index)) {
            self.groups.remove(g);
            self.active = self.active.min(self.groups.len().saturating_sub(1));
        }
        self.open_project(index, window, cx);
    }

    fn find_repo(&self, root: &Path, cx: &App) -> Option<(usize, usize)> {
        self.groups.iter().enumerate().find_map(|(g, group)| {
            group
                .tabs
                .iter()
                .position(|tab| match tab {
                    Tab::Repo(r) => r.read(cx).path == root,
                    _ => false,
                })
                .map(|t| (g, t))
        })
    }

    fn new_repo_tab(&mut self, root: PathBuf, window: &mut Window, cx: &mut Context<Self>) -> Tab {
        Tab::Repo(cx.new(|cx| RepoView::new(root, window, cx)))
    }

    fn open_repo(&mut self, root: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        update_settings(cx, |s| s.add_recent(root.clone()));
        if let Some((g, t)) = self.find_repo(&root, cx) {
            self.close_active_start(cx);
            let (g, t) = self.find_repo(&root, cx).unwrap_or((g, t));
            self.activate(g, t, window, cx);
            return;
        }
        if let Some(project) = settings(cx).project_of(&root) {
            self.open_project(project, window, cx);
            if let Some((g, t)) = self.find_repo(&root, cx) {
                self.activate(g, t, window, cx);
            }
            return;
        }
        let tab = self.new_repo_tab(root, window, cx);
        // Replace a start tab that is showing, or add to the loose group.
        let g = match self.groups.get(self.active) {
            Some(group) if group.project.is_none() => self.active,
            _ => match self.groups.iter().position(|g| g.project.is_none()) {
                Some(g) => g,
                None => {
                    self.groups.push(Group {
                        project: None,
                        tabs: Vec::new(),
                        active: 0,
                    });
                    self.groups.len() - 1
                }
            },
        };
        self.close_active_start(cx);
        let group = &mut self.groups[g];
        group.tabs.push(tab);
        let t = group.tabs.len() - 1;
        self.activate(g, t, window, cx);
    }

    fn open_project(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(project) = settings(cx).projects.get(index).cloned() else {
            return;
        };
        update_settings(cx, |s| {
            if let Some(p) = s.projects.get_mut(index) {
                p.last_opened = now();
            }
        });
        self.close_active_start(cx);
        if let Some(g) = self.groups.iter().position(|g| g.project == Some(index)) {
            let t = self.groups[g].active;
            self.activate(g, t, window, cx);
            return;
        }
        let summary = cx.new(|cx| SummaryView::new(index, cx));
        let sub = cx.subscribe_in(&summary, window, |this, _, event: &OpenRepo, window, cx| {
            if let Some((g, t)) = this.find_repo(&event.0, cx) {
                this.activate(g, t, window, cx);
            }
        });
        self._subscriptions.push(sub);
        let mut tabs = vec![Tab::Summary(summary)];
        for repo in project.repos {
            tabs.push(self.new_repo_tab(repo, window, cx));
        }
        self.groups.push(Group {
            project: Some(index),
            tabs,
            active: 0,
        });
        let g = self.groups.len() - 1;
        self.activate(g, 0, window, cx);
    }

    /// Closes the active tab if it is a start tab (it is replaced by what was
    /// opened from it).
    fn close_active_start(&mut self, cx: &mut Context<Self>) {
        if let Some(group) = self.groups.get_mut(self.active)
            && matches!(group.tabs.get(group.active), Some(Tab::Start))
        {
            group.tabs.remove(group.active);
            group.active = group.active.saturating_sub(1);
            if group.tabs.is_empty() {
                self.groups.remove(self.active);
                self.active = self.active.saturating_sub(1);
            }
        }
        cx.notify();
    }

    fn activate(&mut self, g: usize, t: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(group) = self.groups.get_mut(g) else {
            return;
        };
        if t >= group.tabs.len() {
            return;
        }
        // Choosing a tab leaves the app page.
        self.app_page = None;
        self.active = g;
        group.active = t;
        // The summary is not in the row of tabs (the project button shows
        // it), so the tab's place in the row skips it.
        if !matches!(group.tabs[t], Tab::Summary(_)) {
            let place = group.tabs[..t]
                .iter()
                .filter(|tab| !matches!(tab, Tab::Summary(_)))
                .count();
            self.tabs_scroll.scroll_to_item(place);
        }
        match group.tabs[t].clone() {
            Tab::Repo(repo) => {
                repo.update(cx, |r, cx| {
                    r.ensure_loaded(cx);
                    r.focus(window, cx);
                });
            }
            Tab::Start => {
                self.start.update(cx, |s, cx| s.refresh(cx));
                window.focus(&self.focus, cx);
            }
            Tab::Summary(_) => window.focus(&self.focus, cx),
        }
        cx.notify();
    }

    fn show_start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.groups.is_empty() {
            self.app_page = None;
            cx.notify();
            window.focus(&self.focus, cx);
            return;
        }
        let group = &mut self.groups[self.active];
        if !matches!(group.tabs.get(group.active), Some(Tab::Start)) {
            group.tabs.push(Tab::Start);
        }
        let t = group.tabs.len() - 1;
        let g = self.active;
        self.activate(g, t, window, cx);
    }

    fn group_name(&self, group: &Group, cx: &App) -> String {
        match group.project {
            Some(i) => settings(cx)
                .projects
                .get(i)
                .map(|p| p.name.clone())
                .unwrap_or_default(),
            None => t(cx, "no-project"),
        }
    }

    // Actions.

    /// Clones or creates a repository, then opens it in a tab.
    fn new_repo(&mut self, kind: Kind, window: &mut Window, cx: &mut Context<Self>) {
        let weak = cx.entity().downgrade();
        crate::repo_new::open(kind, window, cx, move |path, window, cx| {
            weak.update(cx, |this, cx| this.open_path(path, window, cx))
                .ok();
        });
    }

    /// The clone form on its GitHub accounts (`add`: on "add an account").
    fn github_accounts(&mut self, add: bool, window: &mut Window, cx: &mut Context<Self>) {
        let weak = cx.entity().downgrade();
        crate::repo_new::open_accounts(add, window, cx, move |path, window, cx| {
            weak.update(cx, |this, cx| this.open_path(path, window, cx))
                .ok();
        });
    }

    fn on_open_folder(&mut self, _: &OpenFolder, window: &mut Window, cx: &mut Context<Self>) {
        self.pick_folder(window, cx);
    }

    fn on_new_tab(&mut self, _: &NewTab, window: &mut Window, cx: &mut Context<Self>) {
        self.show_start(window, cx);
    }

    fn on_close_tab(&mut self, _: &CloseTab, window: &mut Window, cx: &mut Context<Self>) {
        self.close_tab(self.active, None, window, cx);
    }

    /// Closes a tab (the group's active one when `tab` is `None`). Closing a
    /// project's summary closes the whole project. Asks first if a file
    /// edited there is not saved.
    fn close_tab(
        &mut self,
        g: usize,
        tab: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(group) = self.groups.get(g) else {
            return;
        };
        let t = tab.unwrap_or(group.active);
        let closing: Vec<&Tab> = match group.tabs.get(t) {
            Some(Tab::Summary(_)) => group.tabs.iter().collect(),
            Some(tab) => vec![tab],
            None => Vec::new(),
        };
        let unsaved = closing.iter().find_map(|tab| match tab {
            Tab::Repo(view) => view.read(cx).unsaved(cx),
            _ => None,
        });
        let Some(file) = unsaved else {
            return self.close_tab_now(g, Some(t), window, cx);
        };
        let weak = cx.entity().downgrade();
        crate::ops::confirm(
            window,
            crate::state::ta(cx, "unsaved-title", [("file", file.into())]),
            t_(cx, "unsaved-close-body"),
            t_(cx, "unsaved-close"),
            true,
            cx,
            move |window, cx| {
                weak.update(cx, |this, cx| this.close_tab_now(g, Some(t), window, cx))
                    .ok();
            },
        );
    }

    fn close_tab_now(
        &mut self,
        g: usize,
        tab: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(group) = self.groups.get_mut(g) else {
            return;
        };
        let t = tab.unwrap_or(group.active);
        if matches!(group.tabs.get(t), Some(Tab::Summary(_))) {
            group.tabs.clear();
        } else if t < group.tabs.len() {
            group.tabs.remove(t);
        }
        if group.active >= t && group.active > 0 {
            group.active -= 1;
        }
        if group.tabs.is_empty() {
            self.groups.remove(g);
            if self.active >= g && self.active > 0 {
                self.active -= 1;
            }
        }
        if let Some(group) = self.groups.get(self.active) {
            let (g, t) = (self.active, group.active);
            self.activate(g, t, window, cx);
        } else {
            self.start.update(cx, |s, cx| s.refresh(cx));
            window.focus(&self.focus, cx);
        }
        cx.notify();
    }

    fn step_tab(&mut self, step: isize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(group) = self.groups.get(self.active) else {
            return;
        };
        let n = group.tabs.len() as isize;
        let t = (group.active as isize + step).rem_euclid(n) as usize;
        let g = self.active;
        self.activate(g, t, window, cx);
    }

    fn goto_tab(&mut self, n: usize, window: &mut Window, cx: &mut Context<Self>) {
        let g = self.active;
        let Some(group) = self.groups.get(g) else {
            return;
        };
        // Like browsers, 9 is the last tab.
        let t = if n == 9 {
            group.tabs.len().saturating_sub(1)
        } else {
            n - 1
        };
        self.activate(g, t, window, cx);
    }

    fn on_reload(&mut self, _: &Reload, _: &mut Window, cx: &mut Context<Self>) {
        match self.active_tab() {
            Some(Tab::Repo(r)) => r.update(cx, |r, cx| r.reload(cx)),
            Some(Tab::Summary(s)) => s.update(cx, |s, cx| s.reload(cx)),
            _ => self.start.update(cx, |s, cx| s.refresh(cx)),
        }
    }

    fn active_tab(&self) -> Option<Tab> {
        let group = self.groups.get(self.active)?;
        group.tabs.get(group.active).cloned()
    }

    /// The chosen theme (system, light or dark).
    pub fn theme(&self) -> ThemeChoice {
        self.theme
    }

    pub fn set_theme(&mut self, theme: ThemeChoice, window: &mut Window, cx: &mut Context<Self>) {
        self.theme = theme;
        apply_theme(theme, window, cx);
        update_settings(cx, |s| s.theme = theme);
        cx.notify();
    }

    pub fn set_language(&mut self, lang: Lang, cx: &mut Context<Self>) {
        cx.set_global(Strings(Rc::new(I18n::new(lang))));
        update_settings(cx, |s| s.language = Some(lang.code().to_string()));
        cx.refresh_windows();
    }

    // Rendering.

    fn render_tabs(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (fg, muted_fg, hover, bg, border) = (
            theme.foreground,
            theme.muted_foreground,
            theme.list_hover,
            theme.background,
            theme.border,
        );
        let dark = theme.is_dark();
        let Some(group) = self.groups.get(self.active) else {
            return h_flex().flex_1();
        };
        let g = self.active;
        // The project's summary opens from the project button instead.
        let tabs = group
            .tabs
            .iter()
            .enumerate()
            .filter(|(_, tab)| !matches!(tab, Tab::Summary(_)))
            .map(|(i, tab)| {
                let active = i == group.active;
                let (label, icon) = match tab {
                    Tab::Start => (t(cx, "start-tab"), IconName::Plus),
                    Tab::Summary(_) => (t(cx, "project-summary"), IconName::LayoutDashboard),
                    Tab::Repo(r) => (r.read(cx).name(), IconName::Folder),
                };
                keep_clicks(h_flex().id(("tab", i)))
                    .flex_none()
                    .group("tab")
                    .h(px(30.0))
                    .pl_2p5()
                    .pr_1()
                    .gap_1p5()
                    .rounded_md()
                    .text_sm()
                    .cursor_pointer()
                    .when(active, |d| {
                        d.bg(bg)
                            .border_1()
                            .border_color(border)
                            .text_color(fg)
                            .font_weight(FontWeight::MEDIUM)
                    })
                    .when(!active, |d| {
                        d.text_color(muted_fg).hover(move |s| s.bg(hover))
                    })
                    .on_click(
                        cx.listener(move |this, _, window, cx| this.activate(g, i, window, cx)),
                    )
                    .child(Icon::new(icon).xsmall().text_color(if active {
                        base_blue(dark)
                    } else {
                        muted_fg
                    }))
                    .child(div().max_w(px(160.0)).truncate().child(label))
                    .child(
                        div()
                            .id(("close", i))
                            .flex_none()
                            .p_0p5()
                            .rounded_sm()
                            .when(!active, |d| {
                                d.invisible().group_hover("tab", |s| s.visible())
                            })
                            .hover(move |s| s.bg(hover))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.close_tab(g, Some(i), window, cx);
                            }))
                            .child(Icon::new(IconName::Close).xsmall().text_color(muted_fg)),
                    )
            });
        // Arrows move the tabs sideways when they do not fit; the buttons
        // on the right of the bar never move.
        let arrow = |id: &'static str, icon: IconName, step: f32, enabled: bool| {
            no_drag(
                Button::new(id)
                    .ghost()
                    .xsmall()
                    .icon(icon)
                    .disabled(!enabled)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let scroll = &this.tabs_scroll;
                        let (offset, max) = (scroll.offset(), scroll.max_offset());
                        let x = (offset.x + px(step)).clamp(-max.x, px(0.0));
                        scroll.set_offset(point(x, offset.y));
                        cx.notify();
                    })),
            )
        };
        let offset = self.tabs_scroll.offset().x;
        let max = self.tabs_scroll.max_offset().x;
        let overflow = self.tabs_overflow;
        // The new tab button follows the last tab; when the tabs do not fit
        // it stays at the right, after the arrows.
        let new_tab = no_drag(
            Button::new("new-tab")
                .ghost()
                .xsmall()
                .icon(IconName::Plus)
                .tooltip(t(cx, "new-tab"))
                .on_click(cx.listener(|this, _, window, cx| this.show_start(window, cx))),
        );
        let (inside, outside) = if overflow {
            (None, Some(new_tab))
        } else {
            (Some(new_tab), None)
        };
        h_flex()
            .flex_1()
            // A width of zero: the tabs never make the bar wider than the
            // window, so nothing is pushed out on the right.
            .w(px(0.0))
            .min_w_0()
            .gap_1()
            .child(
                h_flex()
                    .id("tabs")
                    .flex_1()
                    .w(px(0.0))
                    .min_w_0()
                    .gap_1()
                    .overflow_x_scroll()
                    .track_scroll(&self.tabs_scroll)
                    .children(tabs)
                    .children(inside),
            )
            .when(overflow, |d| {
                d.child(arrow(
                    "tabs-left",
                    IconName::ChevronLeft,
                    TABS_STEP,
                    offset < px(0.0),
                ))
                .child(arrow(
                    "tabs-right",
                    IconName::ChevronRight,
                    -TABS_STEP,
                    offset > -max,
                ))
            })
            .children(outside)
    }

    fn render_top_bar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (border, bar) = (theme.border, theme.sidebar);
        let weak = cx.entity().downgrade();

        // Project selector.
        let groups: Vec<(usize, String)> = self
            .groups
            .iter()
            .enumerate()
            .map(|(i, g)| (i, self.group_name(g, cx)))
            .collect();
        let open_projects: Vec<usize> = self.groups.iter().filter_map(|g| g.project).collect();
        let others: Vec<(usize, String)> = settings(cx)
            .projects_by_recency()
            .into_iter()
            .filter(|i| !open_projects.contains(i))
            .map(|i| (i, settings(cx).projects[i].name.clone()))
            .collect();
        let selector_label = self
            .groups
            .get(self.active)
            .map(|g| self.group_name(g, cx))
            .unwrap_or_else(|| "Rumbo".to_string());
        let active = self.active;
        let open_label = t(cx, "open-folder");
        // A project's button shows its summary; the arrow next to it opens
        // the list of projects. Without a project the button is the list.
        let summary_at = self
            .groups
            .get(self.active)
            .and_then(|g| g.tabs.iter().position(|tab| matches!(tab, Tab::Summary(_))));
        let summary_on =
            summary_at.is_some_and(|i| self.groups.get(self.active).is_some_and(|g| g.active == i));
        let summary_button = summary_at.map(|i| {
            Button::new("project-summary")
                .ghost()
                .small()
                .icon(
                    Icon::new(IconName::LayoutDashboard)
                        .text_color(base_blue(cx.theme().is_dark())),
                )
                .label(selector_label.clone())
                .selected(summary_on)
                .tooltip(t(cx, "project-summary"))
                .on_click(cx.listener(move |this, _, window, cx| {
                    let g = this.active;
                    this.activate(g, i, window, cx);
                }))
        });
        let menu_button = if summary_at.is_some() {
            Button::new("project")
                .ghost()
                .small()
                .icon(IconName::ChevronDown)
                .tooltip(t(cx, "switch-project"))
        } else {
            Button::new("project")
                .ghost()
                .small()
                .icon(IconName::Folder)
                .label(selector_label)
                .dropdown_caret(true)
        };
        let selector = menu_button.dropdown_menu(move |mut menu, _, _| {
            for (i, name) in &groups {
                let (i, weak) = (*i, weak.clone());
                menu = menu.item(
                    PopupMenuItem::new(name.clone())
                        .checked(i == active)
                        .on_click(move |_, window, cx| {
                            weak.update(cx, |this, cx| {
                                let t = this.groups.get(i).map_or(0, |g| g.active);
                                this.activate(i, t, window, cx);
                            })
                            .ok();
                        }),
                );
            }
            if !others.is_empty() {
                menu = menu.separator();
                for (i, name) in &others {
                    let (i, weak) = (*i, weak.clone());
                    menu = menu.item(PopupMenuItem::new(name.clone()).on_click(
                        move |_, window, cx| {
                            weak.update(cx, |this, cx| this.open_project(i, window, cx))
                                .ok();
                        },
                    ));
                }
            }
            let weak = weak.clone();
            menu.separator()
                .item(
                    PopupMenuItem::new(open_label.clone()).on_click(move |_, window, cx| {
                        weak.update(cx, |this, cx| this.pick_folder(window, cx))
                            .ok();
                    }),
                )
        });

        // The Rumbo button opens the app page (accounts, settings, about).
        let app_button = Button::new("app-page")
            .ghost()
            .small()
            .selected(self.app_page.is_some())
            .tooltip(t(cx, "app-page-tip"))
            .child(
                h_flex()
                    .gap_1p5()
                    .child(img(crate::icons::APP_ICON_SMALL).size(px(18.0)).flex_none())
                    .child(div().text_sm().font_weight(FontWeight::BOLD).child("Rumbo")),
            )
            .on_click(cx.listener(|this, _, window, cx| this.toggle_app_page(window, cx)));

        let row = h_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .pr_2()
            .gap_1()
            .child(no_drag(app_button))
            .when(!self.groups.is_empty(), |d| {
                d.child(div().w(px(1.0)).h(px(18.0)).bg(border))
                    .children(summary_button.map(no_drag))
                    .child(no_drag(selector))
                    .child(div().w(px(1.0)).h(px(18.0)).bg(border))
            })
            .child(self.render_tabs(cx));

        // The window's own title bar: drag to move, double click to maximize,
        // and the minimize, maximize and close buttons in the app's colors.
        TitleBar::new()
            .h(px(46.0))
            .pl_2()
            .bg(bar)
            .border_color(border)
            .child(row)
    }
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Whether the tabs fit is known after layout: check on the next
        // frame and redraw only when it changed (to show or hide arrows).
        cx.on_next_frame(window, |this, _, cx| {
            let overflow = this.tabs_scroll.max_offset().x > px(0.5);
            if overflow != this.tabs_overflow {
                this.tabs_overflow = overflow;
                cx.notify();
            }
        });
        let theme = cx.theme();
        let (bg, fg) = (theme.background, theme.foreground);
        let body: AnyElement = match (&self.app_page, self.active_tab()) {
            (Some((page, _)), _) => page.clone().into_any_element(),
            (None, None | Some(Tab::Start)) => self.start.clone().into_any_element(),
            (None, Some(Tab::Summary(s))) => s.into_any_element(),
            (None, Some(Tab::Repo(r))) => r.into_any_element(),
        };
        v_flex()
            .key_context("Workspace")
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::on_open_folder))
            .on_action(cx.listener(|this, _: &CloneRepo, w, cx| this.new_repo(Kind::Clone, w, cx)))
            .on_action(
                cx.listener(|this, _: &CreateRepo, w, cx| this.new_repo(Kind::Create, w, cx)),
            )
            .on_action(
                cx.listener(|this, _: &AddGithubAccount, w, cx| this.github_accounts(true, w, cx)),
            )
            .on_action(cx.listener(|this, _: &ManageGithubAccounts, w, cx| {
                this.open_app_page(Section::Accounts, w, cx)
            }))
            .on_action(cx.listener(Self::on_new_tab))
            .on_action(cx.listener(Self::on_close_tab))
            .on_action(cx.listener(Self::on_reload))
            .on_action(cx.listener(|_, _: &ShowShortcuts, w, cx| crate::shortcuts::open(w, cx)))
            .on_action(
                cx.listener(|this, _: &ShowAbout, w, cx| this.open_app_page(Section::About, w, cx)),
            )
            .on_action(cx.listener(|this, _: &NextTab, w, cx| this.step_tab(1, w, cx)))
            .on_action(cx.listener(|this, _: &PrevTab, w, cx| this.step_tab(-1, w, cx)))
            .on_action(cx.listener(|this, _: &Tab1, w, cx| this.goto_tab(1, w, cx)))
            .on_action(cx.listener(|this, _: &Tab2, w, cx| this.goto_tab(2, w, cx)))
            .on_action(cx.listener(|this, _: &Tab3, w, cx| this.goto_tab(3, w, cx)))
            .on_action(cx.listener(|this, _: &Tab4, w, cx| this.goto_tab(4, w, cx)))
            .on_action(cx.listener(|this, _: &Tab5, w, cx| this.goto_tab(5, w, cx)))
            .on_action(cx.listener(|this, _: &Tab6, w, cx| this.goto_tab(6, w, cx)))
            .on_action(cx.listener(|this, _: &Tab7, w, cx| this.goto_tab(7, w, cx)))
            .on_action(cx.listener(|this, _: &Tab8, w, cx| this.goto_tab(8, w, cx)))
            .on_action(cx.listener(|this, _: &Tab9, w, cx| this.goto_tab(9, w, cx)))
            .size_full()
            .bg(bg)
            .text_color(fg)
            .child(self.render_top_bar(cx))
            .child(div().flex_1().min_h_0().child(body))
    }
}
