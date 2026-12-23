//! Pull request problems in plain words.

use gpui_kit::component::button::Button;
use gpui_kit::component::{
    ActiveTheme as _, IconName, Sizable as _, WindowExt as _, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use rumbo_core::forge::{ForgeError, Kind, Problem, Unavailable};

use crate::ops::RawText;
use crate::state::{t, ta};

/// What went wrong with `gh` or `glab`, and what to do about it.
pub fn forge_problem_text(e: &ForgeError, cx: &App) -> String {
    let tool = e.kind.tool();
    match e.problem {
        Problem::NotInstalled => ta(
            cx,
            "forge-not-installed",
            [("tool", tool.into()), ("url", e.kind.install_url().into())],
        ),
        Problem::NotLoggedIn => ta(
            cx,
            "forge-not-logged-in",
            [("tool", tool.into()), ("command", e.login_command().into())],
        ),
        Problem::Network => ta(cx, "forge-network", [("forge", e.kind.name().into())]),
        Problem::NoPermission => t(cx, "forge-no-permission"),
        Problem::NotFound => t(cx, "forge-not-found"),
        Problem::AlreadyExists => t(cx, "forge-already-exists"),
        Problem::NotPushed => t(cx, "forge-not-pushed"),
        Problem::OwnPr => t(cx, "forge-own-pr"),
        Problem::NotMergeable => t(cx, "forge-not-mergeable"),
        Problem::HeadChanged => t(cx, "forge-head-changed"),
        Problem::Unknown => ta(cx, "forge-unknown", [("tool", tool.into())]),
    }
}

/// The command a person runs in a terminal, for the explanations.
pub fn command_of(e: &ForgeError) -> Option<String> {
    (e.problem == Problem::NotLoggedIn).then(|| e.login_command())
}

/// Why the pull request section cannot show anything, and how to fix it:
/// a sentence and, when there is one, a command to run.
pub fn unavailable_text(u: &Unavailable, cx: &App) -> (String, Option<String>) {
    match u {
        Unavailable::NoRemote => (t(cx, "prs-no-remote"), None),
        Unavailable::NotForge(host) => (
            ta(cx, "prs-not-forge", [("host", host.clone().into())]),
            None,
        ),
        Unavailable::NotInstalled { kind, .. } => (
            ta(
                cx,
                "prs-not-installed",
                [
                    ("forge", kind.name().into()),
                    ("tool", kind.tool().into()),
                    ("url", kind.install_url().into()),
                ],
            ),
            Some(kind.login_command("")),
        ),
        Unavailable::NotLoggedIn { kind, host } => (
            ta(
                cx,
                "prs-not-logged-in",
                [("tool", kind.tool().into()), ("host", host.clone().into())],
            ),
            Some(kind.login_command(host)),
        ),
    }
}

/// The word for a pull request on this forge ("pull request" or "merge
/// request"), as a message id suffix.
pub fn noun(kind: Kind) -> &'static str {
    match kind {
        Kind::GitHub => "pr",
        Kind::GitLab => "mr",
    }
}

/// A command shown in monospace, to copy into a terminal.
pub fn command_box(command: String, cx: &App) -> Div {
    let theme = cx.theme();
    h_flex()
        .px_2()
        .py_1()
        .rounded_md()
        .border_1()
        .border_color(theme.border)
        .bg(theme.muted)
        .font_family(theme.mono_font_family.clone())
        .text_xs()
        .text_color(theme.foreground)
        .child(command)
}

/// Explains a failed `gh` or `glab` call in a dialog, with the tool's own
/// text on request.
pub fn show_forge_error(window: &mut Window, title: String, e: &ForgeError, cx: &mut App) {
    let explanation = forge_problem_text(e, cx);
    let command = command_of(e);
    let existing = (e.problem == Problem::AlreadyExists)
        .then(|| e.url())
        .flatten();
    let open_label = t(cx, "pr-open-existing");
    let raw = cx.new(|_| {
        RawText::from_tool(
            e.raw.clone(),
            matches!(e.problem, Problem::Unknown | Problem::NotMergeable),
        )
    });
    let ok = t(cx, "ok");
    window.open_alert_dialog(cx, move |alert, _, cx| {
        let command = command.clone().map(|c| command_box(c, cx));
        alert
            .width(px(520.0))
            .title(SharedString::from(title.clone()))
            .description(SharedString::from(explanation.clone()))
            .child(
                v_flex()
                    .gap_2()
                    .when_some(command, |d, c| d.child(c))
                    .when_some(existing.clone(), |d, url| {
                        d.child(
                            h_flex().child(
                                Button::new("open-existing")
                                    .small()
                                    .outline()
                                    .icon(IconName::ExternalLink)
                                    .label(open_label.clone())
                                    .on_click(move |_, _, cx| cx.open_url(&url)),
                            ),
                        )
                    })
                    .child(raw.clone()),
            )
            .ok_text(ok.clone())
    });
}
