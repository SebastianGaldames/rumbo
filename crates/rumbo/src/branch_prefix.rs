//! What can go before a branch's name (`fix/PROJ-123`): the list kept in
//! the "Jira" section and the row of buttons that picks one when a branch
//! is made.

use std::rc::Rc;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Disableable as _, Sizable as _, h_flex};
use gpui_kit::*;

use rumbo_config::Settings;
use rumbo_core::tasks::DEFAULT_PREFIXES;

use crate::state::{settings, t, update_settings};

/// The prefixes to choose from.
pub fn list(cx: &App) -> Vec<String> {
    list_in(settings(cx))
}

pub fn list_in(s: &Settings) -> Vec<String> {
    s.branch_prefixes
        .clone()
        .unwrap_or_else(|| DEFAULT_PREFIXES.map(str::to_string).to_vec())
}

/// Keeps the list; Rumbo's own is kept as "none".
pub fn save(list: Vec<String>, cx: &mut App) {
    update_settings(cx, |s| {
        s.branch_prefixes = (list != DEFAULT_PREFIXES).then_some(list);
    });
}

/// The prefix to start with, empty for none: the last one used, or the
/// first of the list. A format with folders of its own starts without one.
pub fn start(cx: &App) -> String {
    start_in(settings(cx))
}

pub fn start_in(s: &Settings) -> String {
    let list = list_in(s);
    match &s.branch_prefix {
        Some(last) if last.is_empty() || list.contains(last) => last.clone(),
        _ if s.branch_format.as_deref().is_some_and(|f| f.contains('/')) => String::new(),
        _ => list.first().cloned().unwrap_or_default(),
    }
}

/// Starts with this one the next time.
pub fn remember(prefix: &str, cx: &mut App) {
    if settings(cx).branch_prefix.as_deref() != Some(prefix) {
        let prefix = prefix.to_string();
        update_settings(cx, |s| s.branch_prefix = Some(prefix));
    }
}

/// A button for each prefix and one for none; `current` is the one on.
pub fn picker(
    list: &[String],
    current: &str,
    disabled: bool,
    pick: impl Fn(String, &mut Window, &mut App) + 'static,
    cx: &App,
) -> Div {
    let pick = Rc::new(pick);
    let none = (String::new(), t(cx, "branch-no-prefix"));
    let options = list.iter().map(|p| (p.clone(), p.clone())).chain([none]);
    h_flex()
        .flex_wrap()
        .gap_1p5()
        .children(options.enumerate().map(|(i, (prefix, label))| {
            let pick = pick.clone();
            let button = Button::new(("branch-prefix", i));
            // The one on has to stand out at a glance.
            let button = if prefix == current {
                button.primary()
            } else {
                button.outline()
            };
            button
                .xsmall()
                .label(label)
                .disabled(disabled)
                .on_click(move |_, window, cx| pick(prefix.clone(), window, cx))
        }))
}
