//! The window that shows a person what their AI asked Rumbo to do, and
//! waits for their yes. It runs in a process of its own, started by the
//! server: the plan comes as one JSON line on its input, and it prints
//! `yes` or nothing. No key approves: a window that comes up while the
//! person types must not take their Enter for a yes.

use std::io::{Read as _, Write as _};

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme as _, Icon, IconName, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use rumbo_config::ThemeChoice;
use serde_json::Value;

use crate::icons;
use crate::smooth::SmoothScroll as _;
use crate::state::{t, ta};

/// Files listed at most.
const MAX_FILES: usize = 200;

/// Reads the plan. When the server goes away the input ends, and so does
/// this process.
pub fn read_plan() -> Option<Value> {
    let plan = super::read_line()?;
    std::thread::spawn(|| {
        let _ = std::io::stdin().lock().read_to_end(&mut Vec::new());
        std::process::exit(0);
    });
    Some(plan)
}

pub fn open(plan: Value, theme: ThemeChoice, cx: &mut App) {
    let bounds = Bounds::centered(None, size(px(620.0), px(680.0)), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(size(px(420.0), px(320.0))),
        titlebar: Some(TitlebarOptions {
            title: Some("Rumbo".into()),
            ..Default::default()
        }),
        ..Default::default()
    };
    gpui_kit::open_window(options, cx, move |window, cx| {
        crate::workspace::apply_theme(theme, window, cx);
        window.activate_window();
        cx.new(|_| Approval {
            plan,
            scroll: ScrollHandle::new(),
        })
    })
    .detach_and_log_err(cx);
}

struct Approval {
    plan: Value,
    scroll: ScrollHandle,
}

fn text(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_string()
}

fn answer(yes: bool, cx: &mut App) {
    if yes {
        let mut out = std::io::stdout();
        let _ = writeln!(out, "yes").and_then(|()| out.flush());
    }
    cx.quit();
}

impl Approval {
    /// One thing to do: its icon, what it is, and the details.
    fn step(icon: impl Into<Icon>, title: String, cx: &App) -> Div {
        let muted_fg = cx.theme().muted_foreground;
        v_flex().gap_1().child(
            h_flex()
                .gap_2()
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .child(icon.into().small().text_color(muted_fg))
                .child(div().flex_1().min_w_0().child(title)),
        )
    }

    /// A title and its text, set apart as they will be written.
    fn quote(title: String, body: String, cx: &App) -> Div {
        let theme = cx.theme();
        v_flex()
            .ml_6()
            .px_3()
            .py_2()
            .gap_1()
            .rounded_md()
            .bg(theme.muted.opacity(0.5))
            .text_sm()
            .child(div().font_weight(FontWeight::MEDIUM).child(title))
            .when(!body.is_empty(), |d| {
                d.child(div().text_color(theme.muted_foreground).child(body))
            })
    }

    fn steps(&self, cx: &App) -> Vec<Div> {
        let p = &self.plan;
        let muted_fg = cx.theme().muted_foreground;
        let note = |s: String| div().ml_6().text_xs().text_color(muted_fg).child(s);
        let mut out = Vec::new();
        let done: Vec<Div> = p["done"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(|line| note(super::notice::words(super::notice::split_link(line).0, cx)))
            .collect();
        if !done.is_empty() {
            let icon = Icon::new(IconName::Check);
            out.push(Self::step(icon, t(cx, "ai-already"), cx).children(done));
        }
        let c = &p["card"];
        if c.is_object() {
            let title = ta(
                cx,
                "ai-card",
                [
                    ("name", text(&c["project"]).into()),
                    ("title", text(&c["type"]).into()),
                ],
            );
            let subtasks = c["subtasks"].as_array().into_iter().flatten().map(text);
            out.push(
                Self::step(icons::TASKS, title, cx)
                    .child(Self::quote(text(&c["title"]), text(&c["description"]), cx))
                    .children(subtasks.map(|s| note(ta(cx, "ai-subtask", [("title", s.into())]))))
                    .when(c["doing"] == true, |d| {
                        d.child(note(t(cx, "ai-card-doing")))
                    }),
            );
        }
        let b = &p["branch"];
        if b.is_object() {
            let title = ta(cx, "ai-branch", [("name", text(&b["name"]).into())]);
            out.push(Self::step(icons::NEW_BRANCH, title, cx).when_some(
                b["from"].as_str(),
                |d, f| {
                    d.child(note(ta(
                        cx,
                        "ai-branch-from",
                        [("from", f.to_string().into())],
                    )))
                },
            ));
        }
        let c = &p["commit"];
        if c.is_object() {
            let files: &[Value] = c["files"].as_array().map_or(&[], Vec::as_slice);
            let title = ta(
                cx,
                "ai-commit",
                [
                    ("count", files.len().into()),
                    ("branch", text(&c["branch"]).into()),
                ],
            );
            let message = text(&c["message"]);
            let (first, rest) = message.split_once('\n').unwrap_or((&message, ""));
            let mono = cx.theme().mono_font_family.clone();
            let rows = files.iter().take(MAX_FILES).map(|f| {
                h_flex()
                    .gap_2()
                    .child(div().flex_none().w(px(12.0)).child(text(&f[0])))
                    .child(div().flex_1().min_w_0().truncate().child(text(&f[1])))
            });
            let skipped: Vec<String> = c["skipped"]
                .as_array()
                .into_iter()
                .flatten()
                .map(text)
                .collect();
            out.push(
                Self::step(icons::COMMIT, title, cx)
                    .child(Self::quote(first.to_string(), rest.trim().to_string(), cx))
                    .child(
                        v_flex()
                            .ml_6()
                            .pt_1()
                            .text_xs()
                            .font_family(mono)
                            .text_color(muted_fg)
                            .children(rows),
                    )
                    .when(files.len() > MAX_FILES, |d| {
                        d.child(note(format!("+{}", files.len() - MAX_FILES)))
                    })
                    .when(!skipped.is_empty(), |d| {
                        d.child(
                            note(ta(cx, "ai-skipped", [("list", skipped.join(", ").into())]))
                                .text_color(cx.theme().warning),
                        )
                    }),
            );
        }
        if let Some(target) = p["push"].as_str() {
            let title = ta(cx, "ai-push", [("target", target.to_string().into())]);
            out.push(Self::step(IconName::ArrowUp, title, cx));
        }
        let r = &p["pr"];
        if r.is_object() {
            let id = if r["draft"] == true {
                "ai-pr-draft"
            } else {
                "ai-pr"
            };
            let title = ta(cx, id, [("base", text(&r["base"]).into())]);
            out.push(
                Self::step(icons::PULL_REQUEST, title, cx)
                    .child(note(text(&r["where"])))
                    .child(Self::quote(text(&r["title"]), text(&r["body"]), cx)),
            );
        }
        let prs = p["prs"].as_array().into_iter().flatten();
        out.extend(prs.map(|r| Self::pull_request(r, cx)));
        out
    }

    /// One thing to do to a pull request.
    fn pull_request(r: &Value, cx: &App) -> Div {
        let theme = cx.theme();
        let (muted_fg, warning) = (theme.muted_foreground, theme.warning);
        let note = |s: String| div().ml_6().text_xs().text_color(muted_fg).child(s);
        let (icon, id) = match r["action"].as_str().unwrap_or_default() {
            "merge" => (Icon::new(icons::MERGE), "ai-pr-merge"),
            "close" => (Icon::new(IconName::Close), "ai-pr-close"),
            "reopen" => (Icon::new(icons::PULL_REQUEST), "ai-pr-reopen"),
            "ready" => (Icon::new(IconName::Check), "ai-pr-ready"),
            "draft" => (Icon::new(icons::PULL_REQUEST), "ai-pr-to-draft"),
            "comment" => (Icon::new(icons::PULL_REQUEST), "ai-pr-comment"),
            "approve" => (Icon::new(IconName::Check), "ai-pr-approve"),
            "request_changes" => (Icon::new(IconName::TriangleAlert), "ai-pr-changes"),
            "edit" => (Icon::new(icons::EDIT), "ai-pr-edit"),
            "retarget" => (Icon::new(icons::PULL_REQUEST), "ai-pr-retarget"),
            "rerun" => (Icon::new(icons::RELOAD), "ai-pr-rerun"),
            _ => (Icon::new(IconName::Delete), "ai-pr-clean"),
        };
        let args = [
            ("number", r["number"].as_u64().unwrap_or_default().into()),
            ("base", text(&r["base"]).into()),
        ];
        let how = match r["method"].as_str() {
            Some("squash") => Some("pr-merge-squash"),
            Some("rebase") => Some("pr-merge-rebase"),
            _ => None,
        };
        let checks = match r["checks"].as_str() {
            Some("failing") => Some("pr-merge-checks-failing"),
            Some("cancelled") => Some("pr-merge-checks-cancelled"),
            Some("pending") => Some("pr-merge-checks-pending"),
            _ => None,
        };
        let written = text(&r["text"]);
        let (first, rest) = written.split_once('\n').unwrap_or((&written, ""));
        Self::step(icon, ta(cx, id, args), cx)
            .child(note(text(&r["title"])))
            .children(how.map(|id| note(t(cx, id))))
            .children(checks.map(|id| note(t(cx, id)).text_color(warning)))
            .when(!written.is_empty(), |d| {
                d.child(Self::quote(first.to_string(), rest.trim().to_string(), cx))
            })
            .children(
                r["delete"]
                    .as_str()
                    .map(|b| note(ta(cx, "ai-pr-delete", [("branch", b.to_string().into())]))),
            )
    }
}

impl Render for Approval {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let steps = self.steps(cx);
        let started = self.plan["done"].as_array().is_some_and(|d| !d.is_empty());
        let note = if started { "ai-note-rest" } else { "ai-note" };
        let theme = cx.theme();
        let (bg, fg, muted_fg, border) = (
            theme.background,
            theme.foreground,
            theme.muted_foreground,
            theme.border,
        );
        v_flex()
            .size_full()
            .bg(bg)
            .text_color(fg)
            .child(
                h_flex()
                    .flex_none()
                    .gap_3()
                    .px_5()
                    .py_4()
                    .border_b_1()
                    .border_color(border)
                    .child(img(icons::APP_ICON_MEDIUM).size(px(36.0)).flex_none())
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .text_base()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(ta(
                                        cx,
                                        "ai-title",
                                        [("repo", text(&self.plan["repo"]).into())],
                                    )),
                            )
                            .child(div().text_xs().text_color(muted_fg).child(t(cx, note))),
                    ),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(
                        v_flex()
                            .id("ai-steps")
                            .size_full()
                            .overflow_y_scroll()
                            .track_scroll(&self.scroll)
                            .px_5()
                            .py_4()
                            .gap_4()
                            .children(steps),
                    )
                    .smooth_scrollbar(&self.scroll),
            )
            .child(
                h_flex()
                    .flex_none()
                    .justify_end()
                    .gap_2()
                    .px_5()
                    .py_3()
                    .border_t_1()
                    .border_color(border)
                    .child(
                        Button::new("ai-cancel")
                            .outline()
                            .label(t(cx, "cancel"))
                            .on_click(|_, _, cx| answer(false, cx)),
                    )
                    .child(
                        Button::new("ai-approve")
                            .primary()
                            .label(t(cx, "ai-approve"))
                            .on_click(|_, _, cx| answer(true, cx)),
                    ),
            )
    }
}
