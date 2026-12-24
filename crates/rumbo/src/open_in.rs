//! Buttons that take a repository (or a project's folder) elsewhere: its
//! page on the web, a code editor and a terminal. Shared by the
//! repository's action bar and the summary.

use std::path::{Path, PathBuf};

use gpui_kit::component::button::Button;
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, IconName, Sizable as _, WindowExt as _,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use rumbo_core::forge::{GitRemote, RemoteUrl, git_remotes, kind_of_host, parse_remote_url};

use crate::editors::{self, Editor};
use crate::state::{settings, t, ta, update_settings};

/// Where the repository lives on the web, from its remotes: only hosts
/// known to have a page for each repository. Runs git.
pub fn home_of(repo: &Path) -> Option<RemoteUrl> {
    home_in(&git_remotes(repo))
}

/// The same, of remotes already read.
pub fn home_in(remotes: &[GitRemote]) -> Option<RemoteUrl> {
    remotes
        .iter()
        .filter_map(|r| parse_remote_url(&r.url))
        .find(|u| kind_of_host(&u.host, &[], &[]).is_some())
}

/// The GitHub account or organization a repository belongs to.
pub fn github_owner(home: &RemoteUrl) -> Option<String> {
    if home.host != rumbo_core::account::HOST {
        return None;
    }
    home.path.split('/').next().map(str::to_string)
}

/// The picture of the account or organization the repository belongs to (a
/// globe without one); pressing it opens the repository's page.
pub fn home(
    id: impl Into<ElementId>,
    home: &RemoteUrl,
    picture: Option<PathBuf>,
    cx: &App,
) -> AnyElement {
    let theme = cx.theme();
    let (muted_fg, border, accent) = (theme.muted_foreground, theme.border, theme.primary);
    let name = home.path.clone();
    let url = format!("https://{}/{}", home.host, home.path);
    let label = ta(cx, "open-repo-page", [("name", name.clone().into())]);
    div()
        .id(id)
        .role(Role::Link)
        .aria_label(label)
        .flex_none()
        .size(px(26.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(6.0))
        .border_1()
        .border_color(border)
        .overflow_hidden()
        .cursor_pointer()
        .hover(move |s| s.border_color(accent))
        .map(|d| match picture {
            Some(file) => d.child(img(file).size(px(24.0)).rounded(px(5.0))),
            None => d.child(
                Icon::new(crate::icons::BROWSER)
                    .small()
                    .text_color(muted_fg),
            ),
        })
        .tooltip(move |window, cx| Tooltip::new(name.clone()).build(window, cx))
        .on_click(move |_, _, cx| {
            // In the summary the whole row opens the repository.
            cx.stop_propagation();
            cx.open_url(&url)
        })
        .into_any_element()
}

/// Opens `dir` in the preferred code editor.
pub fn editor(id: impl Into<ElementId>, dir: &Path, cx: &App) -> Button {
    let chosen = settings(cx).editor.clone();
    let editor = editors::preferred(editors::installed(), chosen.as_deref());
    let tip = match editor {
        Some(e) => ta(cx, "open-editor", [("editor", e.name.into())]),
        None => t(cx, "open-editor-none"),
    };
    let dir = dir.to_path_buf();
    Button::new(id)
        .small()
        .icon(crate::icons::CODE)
        .accessibility_label(tip.clone())
        .tooltip(tip)
        .disabled(editor.is_none())
        .when_some(editor, |b, e| {
            b.on_click(move |_, window, cx| open_editor(e, &dir, window, cx))
        })
}

/// Chooses which editor opens `dir`, and from then on every folder; only
/// with more than one installed.
pub fn editor_menu(
    id: impl Into<ElementId>,
    dir: &Path,
    style: impl Fn(Button) -> Button,
    cx: &App,
) -> Option<AnyElement> {
    let all = editors::installed();
    if all.len() < 2 {
        return None;
    }
    let chosen = settings(cx).editor.clone();
    let current = editors::preferred(all, chosen.as_deref()).map(|e| e.id);
    let dir = dir.to_path_buf();
    let button = Button::new(id)
        .icon(IconName::ChevronDown)
        .accessibility_label(t(cx, "choose-editor"))
        .tooltip(t(cx, "choose-editor"));
    let menu = style(button).dropdown_menu(move |mut menu, _, _| {
        for e in all {
            let dir = dir.clone();
            menu = menu.item(
                PopupMenuItem::new(e.name)
                    .checked(current == Some(e.id))
                    .on_click(move |_, window, cx| {
                        update_settings(cx, |s| s.editor = Some(e.id.into()));
                        open_editor(e, &dir, window, cx);
                    }),
            );
        }
        menu
    });
    Some(menu.into_any_element())
}

/// Opens a terminal in `dir`.
pub fn terminal(id: impl Into<ElementId>, dir: &Path, tip: String) -> Button {
    let dir = dir.to_path_buf();
    Button::new(id)
        .small()
        .icon(crate::icons::TERMINAL)
        .accessibility_label(tip.clone())
        .tooltip(tip)
        .on_click(move |_, window, cx| {
            if let Err(e) = crate::terminal::open(&dir) {
                let message = ta(cx, "terminal-failed", [("error", e.to_string().into())]);
                window.push_notification(Notification::error(message), cx);
            }
        })
}

fn open_editor(editor: &Editor, dir: &Path, window: &mut Window, cx: &mut App) {
    if let Err(e) = editors::open(editor, dir) {
        let message = ta(
            cx,
            "open-editor-failed",
            [
                ("editor", editor.name.into()),
                ("error", e.to_string().into()),
            ],
        );
        window.push_notification(Notification::error(message), cx);
    }
}
