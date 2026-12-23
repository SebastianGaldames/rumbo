//! "Your AI" in the app page: how to connect the AI a person already uses
//! to Rumbo (see `mcp`). Rumbo only shows what to run or paste: it never
//! changes another program's settings.

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme as _, IconName, Sizable as _, h_flex, v_flex};
use gpui_kit::*;

use crate::mcp::SERVE;
use crate::ops::notify_ok;
use crate::state::t;

/// The program an AI has to start: the AppImage itself, not the copy it
/// unpacks for this run.
fn program() -> String {
    std::env::var("APPIMAGE").unwrap_or_else(|_| {
        std::env::current_exe()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|_| "rumbo".into())
    })
}

fn claude_command(program: &str) -> String {
    format!("claude mcp add --scope user rumbo -- \"{program}\" {SERVE}")
}

/// Codex waits a minute for a tool unless told otherwise, and here a person
/// reads and decides.
fn codex_settings(program: &str) -> String {
    format!(
        "[mcp_servers.rumbo]\ncommand = '{program}'\nargs = [\"{SERVE}\"]\ntool_timeout_sec = 900"
    )
}

fn block(id: &'static str, title: &str, how: String, code: String, cx: &App) -> Div {
    let theme = cx.theme();
    v_flex()
        .gap_2()
        .child(
            div()
                .text_base()
                .font_weight(FontWeight::SEMIBOLD)
                .child(title.to_string()),
        )
        .child(
            div()
                .text_sm()
                .text_color(theme.muted_foreground)
                .child(how),
        )
        .child(
            h_flex()
                .items_start()
                .gap_2()
                .p_3()
                .rounded_md()
                .border_1()
                .border_color(theme.border)
                .bg(theme.muted.opacity(0.4))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_xs()
                        .font_family(theme.mono_font_family.clone())
                        .child(code.clone()),
                )
                .child(
                    Button::new(id)
                        .ghost()
                        .xsmall()
                        .icon(IconName::Copy)
                        .tooltip(t(cx, "ai-copy"))
                        .on_click(move |_, window, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(code.clone()));
                            notify_ok(window, t(cx, "ai-copied"), cx);
                        }),
                ),
        )
}

pub fn body(cx: &App) -> Div {
    let program = program();
    let muted_fg = cx.theme().muted_foreground;
    let text = |id: &str| div().text_sm().text_color(muted_fg).child(t(cx, id));
    v_flex()
        .gap_6()
        .child(
            v_flex()
                .gap_2()
                .child(text("ai-about"))
                .child(text("ai-about-approve")),
        )
        .child(block(
            "copy-claude",
            "Claude Code",
            t(cx, "ai-how-claude"),
            claude_command(&program),
            cx,
        ))
        .child(block(
            "copy-codex",
            "Codex",
            t(cx, "ai-how-codex"),
            codex_settings(&program),
            cx,
        ))
        .child(text("ai-tip"))
}

#[cfg(test)]
mod tests {
    use super::{claude_command, codex_settings};

    #[test]
    fn commands_quote_the_path() {
        let c = claude_command(r"C:\My apps\rumbo.exe");
        assert_eq!(
            c,
            r#"claude mcp add --scope user rumbo -- "C:\My apps\rumbo.exe" --mcp"#
        );
        // A literal string in TOML: backslashes stay as they are.
        assert!(codex_settings(r"C:\a\rumbo.exe").contains(r"command = 'C:\a\rumbo.exe'"));
    }
}
