//! The app page, opened with the Rumbo button of the title bar: a column on
//! the left (accounts, settings, about, open a folder) and the chosen
//! section on the right, over the whole window.

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{ActiveTheme as _, Icon, IconName, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::github_picker::GithubPicker;
use crate::state::t;
use crate::theme::base_blue;
use crate::workspace::Workspace;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Section {
    Accounts,
    Settings,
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
    accounts: Option<Entity<GithubPicker>>,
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
            accounts: None,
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
        if section == Section::Accounts && self.accounts.is_none() {
            self.accounts = Some(cx.new(|cx| GithubPicker::manage(window, cx)));
        }
        cx.notify();
    }

    fn nav_item(
        &self,
        id: &'static str,
        icon: IconName,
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
            .child(Icon::new(icon).small().text_color(if selected {
                base_blue(dark)
            } else {
                muted_fg
            }))
            .child(label)
    }

    fn section_button(
        &self,
        id: &'static str,
        icon: IconName,
        label: &str,
        section: Section,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        self.nav_item(id, icon, t(cx, label), self.section == section, cx)
            .on_click(cx.listener(move |this, _, w, cx| this.show(section, w, cx)))
    }
}

impl Render for AppPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let (bg, sidebar, border) = (theme.background, theme.sidebar, theme.border);
        let (title, body): (String, AnyElement) = match self.section {
            Section::Accounts => (
                t(cx, "menu-accounts"),
                self.accounts
                    .clone()
                    .map_or_else(|| div().into_any_element(), |a| a.into_any_element()),
            ),
            Section::Settings => (
                t(cx, "settings-title"),
                crate::settings_view::body(&self.workspace, cx).into_any_element(),
            ),
            Section::About => (
                t(cx, "about-title"),
                crate::about::body(cx).into_any_element(),
            ),
        };
        let nav = v_flex()
            .flex_none()
            .w(px(220.0))
            .h_full()
            .p_2()
            .gap_0p5()
            .bg(sidebar)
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
            .bg(bg)
            .child(nav)
            .child(
                div()
                    .id("app-page-body")
                    .flex_1()
                    .h_full()
                    .overflow_y_scrollbar()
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
                    ),
            )
    }
}
