//! What was done without asking, where the person chose it: a small window in the corner
//! that does not take the keyboard and leaves on its own. If something
//! failed it stays until the person closes it.

use std::time::Duration;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme as _, IconName, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use rumbo_config::ThemeChoice;
use serde_json::Value;

use crate::icons;
use crate::smooth::SmoothScroll as _;
use crate::state::{t, ta};

const WIDTH: f32 = 400.0;
const HEIGHT: f32 = 250.0;
const MARGIN: f32 = 16.0;
const STAYS: Duration = Duration::from_secs(12);

/// The message with the outcome that goes to this window.
pub fn message(repo: &std::path::Path, result: &Result<String, String>) -> Value {
    let (text, failed) = match result {
        Ok(text) => (text, false),
        Err(text) => (text, true),
    };
    let name = repo.file_name().unwrap_or(repo.as_os_str());
    serde_json::json!({ "repo": name.to_string_lossy(), "done": text, "failed": failed })
}

pub fn open(notice: Value, theme: ThemeChoice, cx: &mut App) {
    let size = size(px(WIDTH), px(HEIGHT));
    let bounds = match cx.primary_display() {
        Some(d) => {
            let area = d.visible_bounds();
            let corner = point(
                area.right() - size.width - px(MARGIN),
                area.bottom() - size.height - px(MARGIN),
            );
            Bounds::new(corner, size)
        }
        None => Bounds::centered(None, size, cx),
    };
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: None,
        kind: WindowKind::PopUp,
        is_resizable: false,
        is_minimizable: false,
        focus: false,
        ..Default::default()
    };
    if notice["failed"] != true {
        cx.spawn(async move |cx| {
            cx.background_executor().timer(STAYS).await;
            cx.update(|cx| cx.quit());
        })
        .detach();
        // Now and then the window misses it and would stay for good. There is
        // nothing to lose here.
        std::thread::spawn(|| {
            std::thread::sleep(STAYS + Duration::from_secs(3));
            std::process::exit(0);
        });
    }
    gpui_kit::open_window(options, cx, move |window, cx| {
        crate::workspace::apply_theme(theme, window, cx);
        cx.new(|_| Notice {
            notice,
            scroll: ScrollHandle::new(),
        })
    })
    .detach_and_log_err(cx);
}

struct Notice {
    notice: Value,
    scroll: ScrollHandle,
}

/// The web address at the end of a line, if it has one.
pub(super) fn split_link(line: &str) -> (&str, Option<&str>) {
    match line.find("https://") {
        Some(i) => (line[..i].trim_end(), Some(line[i..].trim())),
        None => (line, None),
    }
}

/// What was done to a pull request, from a line such as `#4: close done`:
/// its number, with the `#`, and the message.
fn pr_change(line: &str) -> Option<(&str, &'static str)> {
    let (number, verb) = line.strip_suffix(" done")?.split_once(": ")?;
    let id = match verb {
        "comment" => "ai-done-commented",
        "edit" => "ai-done-edited",
        "retarget" => "ai-done-retargeted",
        "ready" => "ai-done-ready",
        "draft" => "ai-done-draft",
        "approve" => "ai-done-approved",
        "request_changes" => "ai-done-changes",
        "rerun" => "ai-done-rerun",
        "close" => "ai-done-closed",
        "reopen" => "ai-done-reopened",
        _ => return None,
    };
    Some((number, id))
}

/// A line of the outcome in the person's language; what is not known, such
/// as an error, is shown as it came.
pub(super) fn words(line: &str, cx: &App) -> String {
    let known = [
        ("card moved to:", "ai-done-moved"),
        ("card:", "ai-done-card"),
        ("branch:", "ai-done-branch"),
        ("commit:", "ai-done-commit"),
        ("pushed:", "ai-done-push"),
        ("pull request:", "ai-done-pr"),
        ("deleted branch:", "ai-done-deleted"),
        ("now on:", "ai-done-now"),
    ];
    if let Some((number, base)) = line.split_once(": merged into ") {
        let args = [
            ("number", number.to_string().into()),
            ("base", base.to_string().into()),
        ];
        return ta(cx, "ai-done-merged", args);
    }
    if let Some((number, id)) = pr_change(line) {
        return ta(cx, id, [("number", number.to_string().into())]);
    }
    for (start, id) in known {
        if let Some(rest) = line.strip_prefix(start) {
            // Without the count of files, which is for the AI.
            let rest = rest.split(" (").next().unwrap_or(rest);
            return format!("{} {}", t(cx, id), rest.trim()).trim().to_string();
        }
    }
    line.to_string()
}

impl Render for Notice {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let failed = self.notice["failed"] == true;
        let repo = self.notice["repo"].as_str().unwrap_or_default().to_string();
        let title = if failed { "ai-failed" } else { "ai-done" };
        let title = ta(cx, title, [("repo", repo.into())]);
        let done = self.notice["done"].as_str().unwrap_or_default();
        let rows: Vec<Div> = done
            .lines()
            .enumerate()
            .map(|(i, line)| {
                let (text, link) = split_link(line);
                // An error may name an address; only what was made opens.
                let link =
                    link.filter(|_| line.starts_with("card:") || line.starts_with("pull request:"));
                let text = if link.is_some() { text } else { line };
                h_flex()
                    .gap_2()
                    .child(div().flex_1().min_w_0().child(words(text, cx)))
                    .when_some(link.map(str::to_string), |d, url| {
                        d.child(
                            Button::new(("ai-open", i))
                                .link()
                                .xsmall()
                                .label(t(cx, "ai-open"))
                                .on_click(move |_, _, cx| cx.open_url(&url)),
                        )
                    })
            })
            .collect();
        let theme = cx.theme();
        v_flex()
            .size_full()
            .bg(theme.background)
            .text_color(theme.foreground)
            .border_1()
            .border_color(if failed { theme.danger } else { theme.border })
            .child(
                h_flex()
                    .flex_none()
                    .gap_2()
                    .px_3()
                    .py_2()
                    .border_b_1()
                    .border_color(theme.border)
                    .child(img(icons::APP_ICON_MEDIUM).size(px(22.0)).flex_none())
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .truncate()
                            .child(title),
                    )
                    .child(
                        Button::new("ai-close")
                            .ghost()
                            .xsmall()
                            .icon(IconName::Close)
                            .on_click(|_, _, cx| cx.quit()),
                    ),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(
                        v_flex()
                            .id("ai-done")
                            .size_full()
                            .overflow_y_scroll()
                            .track_scroll(&self.scroll)
                            .px_3()
                            .py_2()
                            .gap_1()
                            .text_sm()
                            .children(rows),
                    )
                    .smooth_scrollbar(&self.scroll),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{pr_change, split_link};

    #[test]
    fn what_was_done_to_a_pull_request() {
        assert_eq!(pr_change("#4: close done"), Some(("#4", "ai-done-closed")));
        assert_eq!(pr_change("#4: merged into develop"), None);
    }

    #[test]
    fn the_address_apart() {
        assert_eq!(
            split_link("card: AB-1 https://x.atlassian.net/browse/AB-1"),
            ("card: AB-1", Some("https://x.atlassian.net/browse/AB-1"))
        );
        assert_eq!(split_link("branch: fix/AB-1"), ("branch: fix/AB-1", None));
    }
}
