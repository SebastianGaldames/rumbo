//! The app page, opened with the Rumbo button of the title bar: a column on
//! the left (accounts, settings, about, open a folder) and the chosen
//! section on the right, over the whole window.

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{ActiveTheme as _, Icon, IconName, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::ai_page::AiPage;
use crate::github_picker::GithubPicker;
use crate::jira_account::JiraAccountView;
use crate::settings_view::{SettingsView, TaskSettings};
use crate::state::{settings, t};
use crate::theme::base_blue;
use crate::workspace::Workspace;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Section {
    Accounts,
    Settings,
    /// The Jira of each folder and how branches are named (only with an
    /// account connected).
    Jira,
    /// Connecting the AI the person already uses.
    Ai,
    About,
}

pub enum AppPageEvent {
    Close,
    OpenFolder,
}

impl EventEmitter<AppPageEvent> for AppPage {}

pub struct AppPage {
    section: Section,
    workspace: WeakEntity<Workspace>,
    /// Made when the accounts are first shown (it looks for them).
    github: Option<Entity<GithubPicker>>,
    /// The Jira accounts, shown among the accounts and in the Jira section.
    jira: Option<Entity<JiraAccountView>>,
    /// Made when the settings are first shown.
    settings: Option<Entity<SettingsView>>,
    /// Made when a task tool's section is first shown.
    tasks: Option<Entity<TaskSettings>>,
    ai: Option<Entity<AiPage>>,
    focus: FocusHandle,
}

impl AppPage {
    pub fn new(
        section: Section,
        workspace: WeakEntity<Workspace>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut this = Self {
            section,
            workspace,
            github: None,
            jira: None,
            settings: None,
            tasks: None,
            ai: None,
            focus: cx.focus_handle(),
        };
        this.show(section, window, cx);
        this
    }

    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.focus, cx);
    }

    pub fn show(&mut self, section: Section, window: &mut Window, cx: &mut Context<Self>) {
        self.section = section;
        if section == Section::Accounts && self.github.is_none() {
            self.github = Some(cx.new(|cx| GithubPicker::manage(window, cx)));
        }
        if matches!(section, Section::Accounts | Section::Jira) && self.jira.is_none() {
            self.jira = Some(cx.new(|cx| JiraAccountView::new(window, cx)));
        }
        if section == Section::Settings && self.settings.is_none() {
            let workspace = self.workspace.clone();
            self.settings = Some(cx.new(|_| SettingsView::new(workspace)));
        }
        if section == Section::Jira && self.tasks.is_none() {
            self.tasks = Some(cx.new(|cx| TaskSettings::new(window, cx)));
        }
        if section == Section::Ai {
            match &self.ai {
                Some(ai) => ai.update(cx, |ai, cx| ai.refresh(window, cx)),
                None => self.ai = Some(cx.new(|cx| AiPage::new(window, cx))),
            }
        }
        cx.notify();
    }

    fn nav_item(
        &self,
        id: &'static str,
        icon: impl Into<Icon>,
        label: String,
        selected: bool,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let theme = cx.theme();
        let (fg, muted_fg, hover) = (theme.foreground, theme.muted_foreground, theme.list_hover);
        let dark = theme.is_dark();
        h_flex()
            .id(id)
            .h(px(32.0))
            .px_2p5()
            .gap_2()
            .rounded_md()
            .text_sm()
            .cursor_pointer()
            .when(selected, |d| {
                d.bg(base_blue(dark).opacity(0.14))
                    .text_color(fg)
                    .font_weight(FontWeight::MEDIUM)
            })
            .when(!selected, |d| {
                d.text_color(muted_fg).hover(move |s| s.bg(hover))
            })
            .child(icon.into().small().text_color(if selected {
                base_blue(dark)
            } else {
                muted_fg
            }))
            .child(label)
    }

    fn section_button(
        &self,
        id: &'static str,
        icon: impl Into<Icon>,
        label: &str,
        section: Section,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        self.nav_item(id, icon, t(cx, label), self.section == section, cx)
            .on_click(cx.listener(move |this, _, w, cx| this.show(section, w, cx)))
    }
}

/// A titled part of a section (GitHub, Jira).
fn group(title: impl Into<SharedString>, body: impl IntoElement) -> impl IntoElement {
    v_flex()
        .gap_2()
        .child(
            div()
                .text_base()
                .font_weight(FontWeight::SEMIBOLD)
                .child(title.into()),
        )
        .child(body)
}

impl Render for AppPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let (bg, sidebar, border) = (theme.background, theme.sidebar, theme.border);
        let connected = !settings(cx).jira_accounts.is_empty();
        // Disconnecting the last account from the Jira section leaves it
        // open, with the form to connect one.
        let jira = connected || self.section == Section::Jira;
        let about = self.section == Section::About;
        let (title, body): (String, AnyElement) = match self.section {
            Section::Accounts => (
                t(cx, "menu-accounts"),
                v_flex()
                    .gap_6()
                    .children(self.github.clone().map(|v| group("GitHub", v)))
                    .children(self.jira.clone().map(|v| group("Jira", v)))
                    .into_any_element(),
            ),
            Section::Settings => (
                t(cx, "settings-title"),
                match self.settings.clone() {
                    Some(view) => view.into_any_element(),
                    None => div().into_any_element(),
                },
            ),
            Section::Jira => (
                "Jira".to_string(),
                v_flex()
                    .gap_6()
                    .children(self.jira.clone().map(|v| group(t(cx, "menu-accounts"), v)))
                    .when(connected, |d| {
                        d.child(crate::jira_link::list(cx))
                            .children(self.tasks.clone())
                    })
                    .into_any_element(),
            ),
            Section::Ai => (
                t(cx, "ai-section"),
                v_flex().children(self.ai.clone()).into_any_element(),
            ),
            Section::About => (
                t(cx, "about-title"),
                crate::about::body(cx).into_any_element(),
            ),
        };
        // About is a card of its own (icon, name, version): in the middle
        // of the page, without the section title.
        let content: AnyElement = if about {
            v_flex()
                .size_full()
                .min_h(px(360.0))
                .items_center()
                .justify_center()
                .p_8()
                .child(body)
                .into_any_element()
        } else {
            // The others are centered too, but start at the top.
            v_flex()
                .w_full()
                .items_center()
                .child(
                    v_flex()
                        .w_full()
                        .max_w(px(640.0))
                        .px_8()
                        .py_6()
                        .gap_5()
                        .child(
                            div()
                                .text_xl()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(title),
                        )
                        .child(body),
                )
                .into_any_element()
        };
        let nav = v_flex()
            .flex_none()
            .w(px(220.0))
            .h_full()
            .p_2()
            .gap_0p5()
            .bg(crate::glass::surface(sidebar, cx))
            .border_r_1()
            .border_color(border)
            .child(
                h_flex().pb_2().child(
                    Button::new("app-page-back")
                        .ghost()
                        .small()
                        .icon(IconName::ArrowLeft)
                        .label(t(cx, "gh-back"))
                        .tooltip(t(cx, "app-page-back-tip"))
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(AppPageEvent::Close))),
                ),
            )
            .child(self.section_button(
                "nav-accounts",
                IconName::CircleUser,
                "menu-accounts",
                Section::Accounts,
                cx,
            ))
            .child(self.section_button(
                "nav-settings",
                IconName::Settings,
                "menu-settings",
                Section::Settings,
                cx,
            ))
            .when(jira, |d| {
                d.child(self.section_button(
                    "nav-jira",
                    Icon::new(crate::icons::TASKS),
                    "jira-section",
                    Section::Jira,
                    cx,
                ))
            })
            .child(self.section_button("nav-ai", IconName::Bot, "ai-section", Section::Ai, cx))
            .child(self.section_button(
                "nav-about",
                IconName::Info,
                "about-title",
                Section::About,
                cx,
            ))
            .child(div().my_2().h(px(1.0)).bg(border))
            .child(
                self.nav_item(
                    "nav-open",
                    IconName::FolderOpen,
                    t(cx, "open-folder"),
                    false,
                    cx,
                )
                .on_click(cx.listener(|_, _, _, cx| cx.emit(AppPageEvent::OpenFolder))),
            );
        h_flex()
            .id("app-page")
            .key_context("AppPage")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|_, e: &KeyDownEvent, _, cx| {
                if e.keystroke.key == "escape" {
                    cx.emit(AppPageEvent::Close);
                }
            }))
            .size_full()
            .bg(crate::glass::surface(bg, cx))
            .child(nav)
            .child(
                div()
                    .id("app-page-body")
                    .flex_1()
                    .h_full()
                    .overflow_y_scrollbar()
                    .child(content),
            )
    }
}
