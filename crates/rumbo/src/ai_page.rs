//! "Your AI" in the app page: how to connect the AI a person already uses
//! to Rumbo (see `mcp`). Rumbo only shows what to run or paste: it never
//! changes another program's settings.

use std::path::PathBuf;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::select::{SearchableVec, Select, SelectEvent, SelectItem, SelectState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::{
    ActiveTheme as _, Icon, IconName, IndexPath, Sizable as _, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use rumbo_config::AiStep;
use rumbo_i18n::Lang;

use crate::jira_link::{folder_name, place_in, project_folders};
use crate::mcp::SERVE;
use crate::ops::notify_ok;
use crate::state::{settings, t, ta, update_settings};
use crate::suggest::{self, Helper, State};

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

/// A folder to choose, or every one (`None`).
#[derive(Clone)]
pub struct Place {
    path: Option<PathBuf>,
    name: SharedString,
}

impl SelectItem for Place {
    type Value = Option<PathBuf>;

    fn title(&self) -> SharedString {
        self.name.clone()
    }

    fn value(&self) -> &Self::Value {
        &self.path
    }
}

type Places = SearchableVec<Place>;

/// Every folder first, then those opened in Rumbo.
fn places(cx: &App) -> Vec<Place> {
    let s = settings(cx);
    let mut list = project_folders(s);
    // Repositories opened without a folder, and any with its own choice.
    let groups = s.session.iter().flat_map(|o| &o.groups);
    let loose = groups.flat_map(|g| &g.listed).map(|r| place_in(s, r));
    let own = s.ai_places.iter().map(|p| &p.place);
    for (place, name) in loose.chain(own.map(|p| (p.clone(), folder_name(p)))) {
        if !list.iter().any(|(p, _)| *p == place) {
            list.push((place, name));
        }
    }
    let same = |name: &str| list.iter().filter(|(_, n)| n == name).count() > 1;
    let folders = list.iter().map(|(path, name)| Place {
        path: Some(path.clone()),
        // Two with the same name: where each one is.
        name: match path.parent().filter(|_| same(name)) {
            Some(parent) => format!("{name} ({})", parent.display()).into(),
            None => name.clone().into(),
        },
    });
    let all = Place {
        path: None,
        name: t(cx, "ai-auto-all").into(),
    };
    std::iter::once(all).chain(folders).collect()
}

fn step_text(step: AiStep) -> (&'static str, &'static str) {
    match step {
        AiStep::Card => ("ai-step-card", "ai-step-card-what"),
        AiStep::Branch => ("ai-step-branch", "ai-step-branch-what"),
        AiStep::Commit => ("ai-step-commit", "ai-step-commit-what"),
        AiStep::Push => ("ai-step-push", "ai-step-push-what"),
        AiStep::Pr => ("ai-step-pr", "ai-step-pr-what"),
        AiStep::Merge => ("ai-step-merge", "ai-step-merge-what"),
        AiStep::Comment => ("ai-step-comment", "ai-step-comment-what"),
        AiStep::Edit => ("ai-step-edit", "ai-step-edit-what"),
        AiStep::Review => ("ai-step-review", "ai-step-review-what"),
        AiStep::Rerun => ("ai-step-rerun", "ai-step-rerun-what"),
        AiStep::Close => ("ai-step-close", "ai-step-close-what"),
        AiStep::Delete => ("ai-step-delete", "ai-step-delete-what"),
    }
}

/// "Your AI": how to connect it, and what it may do without asking.
pub struct AiPage {
    folder: Entity<SelectState<Places>>,
    /// The folder shown, or every one.
    place: Option<PathBuf>,
}

impl AiPage {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        suggest::look_for_all(cx);
        let folder = cx.new(|cx| {
            let list = SearchableVec::new(places(cx));
            SelectState::new(list, Some(IndexPath::new(0)), window, cx).searchable(true)
        });
        cx.subscribe(&folder, |this, _, e: &SelectEvent<Places>, cx| {
            let SelectEvent::Confirm(place) = e;
            this.place = place.clone().flatten();
            cx.notify();
        })
        .detach();
        Self {
            folder,
            place: None,
        }
    }

    /// The section is shown again: folders may have been opened since.
    pub fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        suggest::look_for_all(cx);
        self.go(self.place.clone(), window, cx);
    }

    fn go(&mut self, place: Option<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        let list = places(cx);
        let found = list.iter().any(|p| p.path == place);
        self.place = place.filter(|_| found);
        let place = self.place.clone();
        self.folder.update(cx, |f, cx| {
            f.set_items(SearchableVec::new(list), window, cx);
            f.set_selected_value(&place, window, cx);
        });
        cx.notify();
    }

    fn set(&mut self, step: AiStep, on: bool, cx: &mut Context<Self>) {
        let place = self.place.clone();
        update_settings(cx, |s| s.set_ai_step(place.as_deref(), step, on));
        cx.notify();
    }

    fn row(&self, step: AiStep, on: bool, cx: &mut Context<Self>) -> Div {
        let muted_fg = cx.theme().muted_foreground;
        let (name, what) = step_text(step);
        h_flex()
            .px_4()
            .py_2p5()
            .gap_3()
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(div().text_sm().child(t(cx, name)))
                    .child(div().text_xs().text_color(muted_fg).child(t(cx, what))),
            )
            .child(
                Switch::new(name)
                    .checked(on)
                    .accessibility_label(t(cx, name))
                    .on_click(cx.listener(move |this, on: &bool, _, cx| this.set(step, *on, cx))),
            )
    }

    /// The switches of the folder chosen above them, or of every folder.
    fn automatic(&self, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme();
        let (muted_fg, border, card) = (theme.muted_foreground, theme.border, theme.sidebar);
        let s = settings(cx);
        let own = self.place.as_ref().map(|p| s.ai_own(p).is_some());
        let on = match &self.place {
            Some(p) => s.ai_steps(p).to_vec(),
            None => s.ai_alone.clone(),
        };
        let text = |id: &str| div().text_sm().text_color(muted_fg).child(t(cx, id));
        let head = v_flex()
            .gap_2()
            .child(
                div()
                    .text_base()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(t(cx, "ai-auto")),
            )
            .child(text("ai-auto-about"))
            .child(text("ai-auto-except"));
        let small = |id: &str| div().text_xs().text_color(muted_fg).child(t(cx, id));
        let which = match own {
            None => small("ai-auto-all-about"),
            Some(true) => small("ai-auto-own"),
            Some(false) => small("ai-auto-follows"),
        };
        let title = |id: &str| small(id).px_4().pt_3().font_weight(FontWeight::SEMIBOLD);
        let (here, online) = (title("ai-auto-here"), title("ai-auto-online"));
        let prs = title("ai-auto-prs");
        let mut rows = |steps: &[AiStep]| -> Vec<Div> {
            let rows = steps.iter();
            rows.map(|s| self.row(*s, on.contains(s), cx)).collect()
        };
        let here_rows = rows(&[AiStep::Branch, AiStep::Commit]);
        let online_rows = rows(&[AiStep::Card, AiStep::Push, AiStep::Pr]);
        let pr_rows = rows(&[
            AiStep::Comment,
            AiStep::Edit,
            AiStep::Review,
            AiStep::Rerun,
            AiStep::Merge,
            AiStep::Close,
            AiStep::Delete,
        ]);
        head.child(
            Select::new(&self.folder)
                .small()
                .accessibility_label(t(cx, "ai-auto-folder"))
                .search_placeholder(t(cx, "ai-auto-search")),
        )
        .child(
            h_flex()
                .gap_2()
                .min_h(px(24.0))
                .child(which.flex_1().min_w_0())
                .when(own == Some(true), |d| {
                    d.child(
                        Button::new("ai-auto-follow")
                            .outline()
                            .xsmall()
                            .label(t(cx, "ai-auto-follow"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Some(p) = this.place.clone() {
                                    update_settings(cx, |s| s.follow_ai_alone(&p));
                                    cx.notify();
                                }
                            })),
                    )
                }),
        )
        .child(
            v_flex()
                .rounded_lg()
                .border_1()
                .border_color(border)
                .bg(crate::glass::reading(card, cx))
                .overflow_hidden()
                .child(here)
                .children(here_rows)
                .child(div().mt_1().h(px(1.0)).bg(border))
                .child(online)
                .children(online_rows)
                .child(div().mt_1().h(px(1.0)).bg(border))
                .child(prs)
                .children(pr_rows)
                .pb_1(),
        )
        .children(self.others(cx))
    }

    /// Which program suggests commit messages, or none.
    fn commits(&self, cx: &mut Context<Self>) -> Div {
        let now = suggest::chosen(cx);
        let state = |h: Helper, cx: &App| {
            let (id, command) = match suggest::state(h, cx) {
                State::Unknown => ("suggest-state-looking", ""),
                State::Missing => ("suggest-state-missing", h.install()),
                State::SignedOut => ("suggest-state-signed-out", h.sign_in()),
                // Whether it has a session is known only on asking it.
                State::Ready if h == Helper::Copilot => ("suggest-state-installed", h.sign_in()),
                State::Ready => ("suggest-state-ready", ""),
            };
            ta(cx, id, [("command", command.into())])
        };
        let theme = cx.theme();
        let (muted_fg, border, card, hover) = (
            theme.muted_foreground,
            theme.border,
            theme.sidebar,
            theme.list_hover,
        );
        let s = settings(cx);
        let asks = now.is_none_or(|h| s.commit_ai_unasked != Some(h.consent()));
        let alone = s.commit_ai_auto;
        let switches = [("suggest-ask", asks), ("suggest-auto", alone)].map(|(id, on)| {
            h_flex()
                .px_4()
                .py_2p5()
                .gap_3()
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .child(div().text_sm().child(t(cx, id)))
                        .child(
                            div()
                                .text_xs()
                                .text_color(muted_fg)
                                .child(t(cx, &format!("{id}-about"))),
                        ),
                )
                .child(
                    Switch::new(id)
                        .checked(on)
                        .accessibility_label(t(cx, id))
                        .on_click(cx.listener(move |_, on: &bool, _, cx| {
                            let on = *on;
                            update_settings(cx, |s| match id {
                                "suggest-ask" => {
                                    let helper = now.filter(|_| !on);
                                    s.commit_ai_unasked = helper.map(|h| h.consent());
                                }
                                _ => s.commit_ai_auto = on,
                            });
                            cx.notify();
                        })),
                )
        });
        let choices = Helper::ALL.map(Some).into_iter().chain([None]);
        let rows: Vec<_> = choices
            .map(|helper| {
                let on = helper == now;
                let id = helper.map_or("off", Helper::id);
                let name = match helper {
                    Some(h) => h.name().to_string(),
                    None => t(cx, "suggest-off"),
                };
                let about = match helper {
                    Some(h) => state(h, cx),
                    None => t(cx, "suggest-off-about"),
                };
                h_flex()
                    .id(SharedString::from(format!("commit-ai-{id}")))
                    .px_4()
                    .py_2p5()
                    .gap_3()
                    .cursor_pointer()
                    .hover(move |s| s.bg(hover))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(div().text_sm().child(name))
                            .when(!about.is_empty(), |d| {
                                d.child(div().text_xs().text_color(muted_fg).child(about))
                            }),
                    )
                    .when(on, |d| d.child(Icon::new(IconName::Check).small()))
                    .on_click(cx.listener(move |_, _, _, cx| {
                        update_settings(cx, |s| s.commit_ai = Some(id.into()));
                        suggest::look_for_all(cx);
                        cx.refresh_windows();
                    }))
            })
            .collect();
        v_flex()
            .gap_2()
            .child(
                div()
                    .text_base()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(t(cx, "suggest-title")),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(muted_fg)
                    .child(t(cx, "suggest-about")),
            )
            .child(
                v_flex()
                    .rounded_lg()
                    .border_1()
                    .border_color(border)
                    .bg(crate::glass::reading(card, cx))
                    .overflow_hidden()
                    .children(rows)
                    .when(now.is_some(), |d| {
                        d.child(div().h(px(1.0)).bg(border)).children(switches)
                    }),
            )
    }

    /// The languages an AI writes in: commits apart from Jira cards.
    fn languages(&self, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme();
        let (muted_fg, border, card) = (theme.muted_foreground, theme.border, theme.sidebar);
        let s = settings(cx);
        let of = |code: &Option<String>| code.as_deref().and_then(Lang::from_code);
        let rows = [
            ("ai-language-commits", of(&s.commit_language)),
            ("ai-language-cards", of(&s.card_language)),
        ]
        .map(|(id, now)| {
            // As the ones there are, then each language in its own words.
            let choices = [None, Some(Lang::Es), Some(Lang::En)];
            let bar = TabBar::new(id)
                .segmented()
                .small()
                .selected_index(choices.iter().position(|c| *c == now).unwrap_or(0))
                .on_click(cx.listener(move |_, ix: &usize, _, cx| {
                    let Some(choice) = choices.get(*ix) else {
                        return;
                    };
                    let code = choice.map(|l| l.code().to_string());
                    update_settings(cx, |s| match id {
                        "ai-language-commits" => s.commit_language = code,
                        _ => s.card_language = code,
                    });
                    cx.notify();
                }))
                .children(choices.map(|c| {
                    Tab::new().label(match c {
                        None => t(cx, "ai-language-same"),
                        Some(Lang::Es) => "Español".to_string(),
                        Some(Lang::En) => "English".to_string(),
                    })
                }));
            h_flex()
                .px_4()
                .py_2p5()
                .gap_3()
                .flex_wrap()
                .child(
                    v_flex()
                        .flex_1()
                        .min_w(px(180.0))
                        .child(div().text_sm().child(t(cx, id)))
                        .child(
                            div()
                                .text_xs()
                                .text_color(muted_fg)
                                .child(t(cx, &format!("{id}-about"))),
                        ),
                )
                .child(div().flex_none().child(bar))
        });
        v_flex()
            .gap_2()
            .child(
                div()
                    .text_base()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(t(cx, "ai-language")),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(muted_fg)
                    .child(t(cx, "ai-language-about")),
            )
            .child(
                v_flex()
                    .rounded_lg()
                    .border_1()
                    .border_color(border)
                    .bg(crate::glass::reading(card, cx))
                    .overflow_hidden()
                    .children(rows),
            )
    }

    /// The folders with a choice of their own, to find them among many.
    fn others(&self, cx: &mut Context<Self>) -> Option<Div> {
        let own: Vec<PathBuf> = settings(cx)
            .ai_places
            .iter()
            .map(|p| p.place.clone())
            .filter(|p| Some(p) != self.place.as_ref())
            .collect();
        if own.is_empty() {
            return None;
        }
        let names = places(cx);
        let buttons = own.into_iter().enumerate().filter_map(|(i, path)| {
            let place = names.iter().find(|p| p.path.as_ref() == Some(&path))?;
            Some(
                Button::new(("ai-own", i))
                    .outline()
                    .xsmall()
                    .label(place.name.clone())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.go(Some(path.clone()), window, cx)
                    })),
            )
        });
        let buttons: Vec<_> = buttons.collect();
        Some(
            h_flex()
                .gap_2()
                .flex_wrap()
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(t(cx, "ai-auto-others")),
                )
                .children(buttons),
        )
    }
}

impl Render for AiPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let program = program();
        let muted_fg = cx.theme().muted_foreground;
        let automatic = self.automatic(cx);
        let commits = self.commits(cx);
        let languages = self.languages(cx);
        let text = |id: &str| div().text_sm().text_color(muted_fg).child(t(cx, id));
        v_flex()
            .gap_6()
            .child(commits)
            .child(languages)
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
            .child(automatic)
    }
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
