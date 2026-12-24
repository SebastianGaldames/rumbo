//! Settings, shown in the app page: the theme and the language
//! ([`SettingsView`]), and how branches made from a task are named
//! ([`TaskSettings`], in the section of each connected task tool).

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::{ActiveTheme as _, Icon, IconName, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rumbo_config::{RonTheme, ThemeChoice};
use rumbo_core::tasks::{self, DEFAULT_BRANCH_FORMAT};
use rumbo_i18n::Lang;

use crate::branch_prefix;
use crate::glass;
use crate::state::{i18n, settings, t, ta, update_settings};
use crate::theme::base_blue;
use crate::workspace::Workspace;

/// The ready-made branch name formats, in the order shown; the default
/// first. Anything else is "custom".
const PRESETS: [(&str, &str); 2] = [
    (DEFAULT_BRANCH_FORMAT, "settings-branch-key-title"),
    ("{key}", "settings-branch-key"),
];

pub struct SettingsView {
    workspace: WeakEntity<Workspace>,
    /// The opacity of the glass, and the least it was made with.
    opacity: Option<(u32, Entity<SliderState>, Subscription)>,
}

impl SettingsView {
    pub fn new(workspace: WeakEntity<Workspace>) -> Self {
        Self {
            workspace,
            opacity: None,
        }
    }

    /// The opacity slider; made again when the least to choose changes.
    fn opacity_slider(&mut self, cx: &mut Context<Self>) -> Entity<SliderState> {
        let glass = glass::current(cx);
        let least = glass.least();
        if let Some((made, slider, _)) = &self.opacity
            && *made == least
        {
            return slider.clone();
        }
        let slider = cx.new(|_| {
            SliderState::new()
                .min(least as f32)
                .max(100.0)
                .step(1.0)
                .default_value(glass.opacity() as f32)
        });
        // Seen while dragging, saved when let go.
        let sub = cx.subscribe(&slider, |_, _, e: &SliderEvent, cx| {
            match e {
                SliderEvent::Change(v) => glass::preview(v.end().round() as u32, cx),
                SliderEvent::Release(v) => {
                    let opacity = v.end().round() as u32;
                    update_settings(cx, |s| s.glass_opacity = Some(opacity));
                    glass::preview(opacity, cx);
                }
            }
            cx.notify();
        });
        self.opacity = Some((least, slider.clone(), sub));
        slider
    }
}

/// How branches made from a task are named: a preset, or the person's own.
pub struct TaskSettings {
    /// A format of the person's own, used when `custom` is chosen.
    format: Entity<InputState>,
    custom: bool,
    /// A prefix to add to the list.
    prefix: Entity<InputState>,
    _subscriptions: [Subscription; 2],
}

/// Saves a branch name format; Rumbo's default is kept as "none".
fn save_format(value: &str, cx: &mut App) {
    let value = value.trim().to_string();
    update_settings(cx, |s| {
        s.branch_format = (!value.is_empty() && value != DEFAULT_BRANCH_FORMAT).then_some(value)
    });
}

impl TaskSettings {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let current = settings(cx).branch_format.clone().unwrap_or_default();
        let custom = !current.is_empty() && !PRESETS.iter().any(|(f, _)| *f == current);
        let format = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("{key}/{title}")
                .default_value(if custom { current } else { String::new() })
        });
        // A custom format is saved as it is typed.
        let sub = cx.subscribe(&format, |this: &mut Self, input, e: &InputEvent, cx| {
            if let InputEvent::Change = e {
                if this.custom {
                    save_format(&input.read(cx).value(), cx);
                }
                cx.notify();
            }
        });
        let prefix = cx.new(|cx| {
            InputState::new(window, cx).placeholder(t(cx, "settings-prefix-placeholder"))
        });
        let add = cx.subscribe_in(
            &prefix,
            window,
            |this: &mut Self, _, e: &InputEvent, window, cx| {
                if let InputEvent::PressEnter { .. } = e {
                    this.add_prefix(window, cx);
                }
            },
        );
        Self {
            format,
            custom,
            prefix,
            _subscriptions: [sub, add],
        }
    }

    fn add_prefix(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(prefix) = tasks::clean_prefix(&self.prefix.read(cx).value()) else {
            return;
        };
        let mut list = branch_prefix::list(cx);
        if !list.contains(&prefix) {
            list.push(prefix);
            branch_prefix::save(list, cx);
        }
        self.prefix.update(cx, |s, cx| {
            s.set_value("", window, cx);
            s.focus(window, cx);
        });
        cx.notify();
    }

    /// The prefixes, each with a way to take it out, and a field for more.
    fn render_prefixes(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let (muted_fg, border, card) = (theme.muted_foreground, theme.border, theme.sidebar);
        let mono = theme.mono_font_family.clone();
        let list = branch_prefix::list(cx);
        let chips: Vec<AnyElement> = list
            .iter()
            .enumerate()
            .map(|(i, prefix)| {
                let gone = prefix.clone();
                h_flex()
                    .pl_2()
                    .pr_0p5()
                    .py_0p5()
                    .gap_1()
                    .rounded_md()
                    .border_1()
                    .border_color(border)
                    .text_xs()
                    .font_family(mono.clone())
                    .child(format!("{prefix}/"))
                    .child(
                        Button::new(("prefix-remove", i))
                            .ghost()
                            .xsmall()
                            .icon(IconName::Close)
                            .tooltip(t(cx, "settings-prefix-remove"))
                            .on_click(cx.listener(move |_, _, _, cx| {
                                let mut list = branch_prefix::list(cx);
                                list.retain(|p| *p != gone);
                                branch_prefix::save(list, cx);
                                cx.notify();
                            })),
                    )
                    .into_any_element()
            })
            .collect();
        v_flex()
            .gap_2()
            .pt_4()
            .child(
                div()
                    .text_base()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(t(cx, "settings-prefixes")),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(muted_fg)
                    .child(t(cx, "settings-prefixes-about")),
            )
            .child(
                v_flex()
                    .p_4()
                    .gap_3()
                    .rounded_lg()
                    .border_1()
                    .border_color(border)
                    .bg(crate::glass::reading(card, cx))
                    .when(!chips.is_empty(), |d| {
                        d.child(h_flex().flex_wrap().gap_2().children(chips))
                    })
                    .child(
                        h_flex()
                            .gap_2()
                            .child(div().flex_1().child(Input::new(&self.prefix).small()))
                            .child(
                                Button::new("prefix-add")
                                    .outline()
                                    .small()
                                    .label(t(cx, "settings-prefix-add"))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.add_prefix(window, cx)
                                    })),
                            ),
                    ),
            )
            .into_any_element()
    }

    /// The chosen format: a preset's index, or `PRESETS.len()` for custom.
    fn chosen(&self, cx: &App) -> usize {
        if self.custom {
            return PRESETS.len();
        }
        let current = settings(cx)
            .branch_format
            .as_deref()
            .unwrap_or(DEFAULT_BRANCH_FORMAT);
        PRESETS
            .iter()
            .position(|(f, _)| *f == current)
            .unwrap_or(PRESETS.len())
    }

    fn choose_format(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        match PRESETS.get(i) {
            Some((format, _)) => {
                self.custom = false;
                save_format(format, cx);
            }
            None => {
                self.custom = true;
                let typed = self.format.read(cx).value().to_string();
                if !typed.trim().is_empty() {
                    save_format(&typed, cx);
                }
                self.format.update(cx, |s, cx| s.focus(window, cx));
            }
        }
        cx.notify();
    }
}

impl Render for SettingsView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let glass = glass::current(cx);
        let slider = glass.theme.map(|_| self.opacity_slider(cx));
        let theme = cx.theme();
        let (muted_fg, border, fg, card) = (
            theme.muted_foreground,
            theme.border,
            theme.foreground,
            theme.sidebar,
        );
        let current = self
            .workspace
            .upgrade()
            .map_or(ThemeChoice::System, |w| w.read(cx).theme());
        let lang = i18n(cx).lang();

        let group = || {
            v_flex()
                .rounded_lg()
                .border_1()
                .border_color(border)
                .bg(crate::glass::reading(card, cx))
                .overflow_hidden()
        };
        // A setting: what it is on the left, its control on the right.
        let row = |first: bool, title: String, about: String, control: AnyElement| {
            h_flex()
                .px_4()
                .py_3()
                .gap_4()
                .justify_between()
                .when(!first, |d| d.border_t_1().border_color(border))
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap_0p5()
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(fg)
                                .child(title),
                        )
                        .child(div().text_xs().text_color(muted_fg).child(about)),
                )
                .child(div().flex_none().child(control))
        };

        let workspace = self.workspace.clone();
        let choices = [ThemeChoice::System, ThemeChoice::Light, ThemeChoice::Dark];
        let theme_bar = TabBar::new("settings-theme")
            .segmented()
            .small()
            // None is marked while a RON theme is on.
            .when(glass.theme.is_none(), |bar| {
                bar.selected_index(choices.iter().position(|c| *c == current).unwrap_or(0))
            })
            .on_click(move |ix: &usize, window, cx| {
                if let Some(choice) = choices.get(*ix).copied() {
                    workspace
                        .update(cx, |w, cx| w.set_theme(choice, window, cx))
                        .ok();
                }
            })
            .child(
                Tab::new()
                    .prefix(
                        div()
                            .pl_2()
                            .child(Icon::new(crate::icons::SYSTEM_THEME).xsmall()),
                    )
                    .label(t(cx, "settings-theme-system")),
            )
            .child(
                Tab::new()
                    .prefix(div().pl_2().child(Icon::new(IconName::Sun).xsmall()))
                    .label(t(cx, "settings-theme-light")),
            )
            .child(
                Tab::new()
                    .prefix(div().pl_2().child(Icon::new(IconName::Moon).xsmall()))
                    .label(t(cx, "settings-theme-dark")),
            );
        let workspace = self.workspace.clone();
        let rons = [RonTheme::Glass, RonTheme::DarkGlass];
        let ron_bar = TabBar::new("settings-ron-theme")
            .segmented()
            .small()
            .when_some(
                rons.iter().position(|r| Some(*r) == glass.theme),
                |bar, ix| bar.selected_index(ix),
            )
            .on_click(move |ix: &usize, window, cx| {
                if let Some(ron) = rons.get(*ix).copied() {
                    workspace
                        .update(cx, |w, cx| w.set_ron_theme(ron, window, cx))
                        .ok();
                }
            })
            .children(rons.map(|ron| {
                let dark = glass::is_dark(ron);
                let (icon, name) = if dark {
                    (IconName::Moon, "settings-ron-dark-glass")
                } else {
                    (IconName::Sun, "settings-ron-glass")
                };
                Tab::new()
                    .prefix(div().pl_2().child(Icon::new(icon).xsmall()))
                    .label(t(cx, name))
            }));
        let workspace = self.workspace.clone();
        // Each language is named in its own words.
        let lang_bar = TabBar::new("settings-language")
            .segmented()
            .small()
            .selected_index(Lang::ALL.iter().position(|l| *l == lang).unwrap_or(0))
            .on_click(move |ix: &usize, _, cx| {
                if let Some(l) = Lang::ALL.get(*ix).copied() {
                    workspace.update(cx, |w, cx| w.set_language(l, cx)).ok();
                }
            })
            .children(Lang::ALL.map(|l| {
                Tab::new().label(match l {
                    Lang::Es => "Español",
                    Lang::En => "English",
                })
            }));
        // Updates: on or off, and where they stand.
        let can_update = crate::updater::can_update();
        let updates_on = settings(cx).auto_update == Some(true);
        let updates_bar = TabBar::new("settings-updates")
            .segmented()
            .small()
            .selected_index(if updates_on { 0 } else { 1 })
            .on_click(|ix: &usize, window, cx| {
                crate::updater::set_enabled(*ix == 0, window.window_handle(), cx);
            })
            .child(Tab::new().label(t(cx, "settings-updates-on")))
            .child(Tab::new().label(t(cx, "settings-updates-off")));
        use crate::updater::Status;
        let version = crate::updater::current_version();
        let updates_about = if !can_update {
            ta(cx, "settings-updates-manual", [("version", version.into())])
        } else {
            match crate::updater::status(cx) {
                Status::Ready(v) => ta(cx, "update-ready", [("version", v.into())]),
                Status::Downloading(v) => {
                    ta(cx, "settings-updates-downloading", [("version", v.into())])
                }
                Status::Checking => t(cx, "settings-updates-checking"),
                Status::UpToDate => {
                    ta(cx, "settings-updates-latest", [("version", version.into())])
                }
                Status::Failed(_) => t(cx, "settings-updates-failed"),
                Status::Idle => ta(cx, "settings-updates-about", [("version", version.into())]),
            }
        };
        let updates_control = if can_update {
            h_flex()
                .gap_2()
                .when(crate::updater::ready(cx), |d| {
                    d.child(
                        Button::new("settings-update-restart")
                            .small()
                            .primary()
                            .label(t(cx, "update-restart"))
                            .on_click(|_, _, cx| crate::updater::restart_now(cx)),
                    )
                })
                .child(updates_bar)
                .into_any_element()
        } else {
            div().into_any_element()
        };
        let themes = group().child(row(
            true,
            t(cx, "settings-theme"),
            t(cx, "settings-theme-about"),
            theme_bar.into_any_element(),
        ));
        let ron = group()
            .child(row(
                true,
                t(cx, "settings-ron-style"),
                t(cx, "settings-ron-about"),
                ron_bar.into_any_element(),
            ))
            .when_some(slider, |d, slider| {
                d.child(row(
                    false,
                    t(cx, "settings-ron-opacity"),
                    t(cx, "settings-ron-opacity-about"),
                    h_flex()
                        .gap_3()
                        .child(div().w(px(180.0)).child(
                            Slider::new(&slider).accessibility_label(t(cx, "settings-ron-opacity")),
                        ))
                        .child(
                            div()
                                .w(px(40.0))
                                .text_right()
                                .text_sm()
                                .child(format!("{}%", glass.opacity())),
                        )
                        .into_any_element(),
                ))
                .child(row(
                    false,
                    t(cx, "settings-ron-text"),
                    t(cx, "settings-ron-text-about"),
                    Switch::new("settings-ron-text")
                        .checked(glass.text_first)
                        .accessibility_label(t(cx, "settings-ron-text"))
                        .on_click(|on: &bool, _, cx| {
                            update_settings(cx, |s| s.glass_free = !*on);
                            glass::adjust(cx);
                        })
                        .into_any_element(),
                ))
            });
        let rest = group()
            .child(row(
                true,
                t(cx, "settings-language"),
                t(cx, "settings-language-about"),
                lang_bar.into_any_element(),
            ))
            .child(row(
                false,
                t(cx, "settings-updates"),
                updates_about,
                updates_control,
            ));
        v_flex()
            .gap_5()
            .child(themes)
            .child(
                v_flex()
                    .gap_2()
                    .child(
                        div()
                            .text_base()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(t(cx, "settings-ron")),
                    )
                    .child(ron),
            )
            .child(rest)
    }
}

impl Render for TaskSettings {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let (muted_fg, border, fg, card, hover) = (
            theme.muted_foreground,
            theme.border,
            theme.foreground,
            theme.sidebar,
            theme.list_hover,
        );
        let accent = base_blue(theme.is_dark());
        let mono = theme.mono_font_family.clone();
        let group = || {
            v_flex()
                .rounded_lg()
                .border_1()
                .border_color(border)
                .bg(crate::glass::reading(card, cx))
                .overflow_hidden()
        };
        {
            let chosen = self.chosen(cx);
            let sample = t(cx, "settings-branch-example-title");
            // As a branch would be named now, prefix included.
            let (prefix, known) = (branch_prefix::start(cx), branch_prefix::list(cx));
            let example = |format: &str| {
                let name = tasks::branch_name(format, "PROJ-123", &sample);
                tasks::with_prefix(&name, &prefix, &known)
            };
            let option = |i: usize, label: String, example: Option<String>| {
                let on = i == chosen;
                h_flex()
                    .id(("branch-format", i))
                    .px_4()
                    .py_2p5()
                    .gap_3()
                    .cursor_pointer()
                    .when(i > 0, |d| d.border_t_1().border_color(border))
                    .hover(move |s| s.bg(hover))
                    .on_click(
                        cx.listener(move |this, _, window, cx| this.choose_format(i, window, cx)),
                    )
                    .child(
                        h_flex()
                            .flex_none()
                            .size(px(16.0))
                            .justify_center()
                            .rounded_full()
                            .border_1()
                            .border_color(if on { accent } else { border })
                            .when(on, |d| {
                                d.child(div().size(px(8.0)).rounded_full().bg(accent))
                            }),
                    )
                    .child(
                        div()
                            .w(px(170.0))
                            .flex_none()
                            .text_sm()
                            .text_color(fg)
                            .child(label),
                    )
                    .children(example.map(|e| {
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_xs()
                            .font_family(mono.clone())
                            .text_color(muted_fg)
                            .child(e)
                    }))
            };
            let mut list = group();
            for (i, (format, label)) in PRESETS.iter().enumerate() {
                list = list.child(option(i, t(cx, label), Some(example(format))));
            }
            let typed = self.format.read(cx).value().to_string();
            let custom_example = (self.custom && !typed.trim().is_empty()).then(|| example(&typed));
            list = list.child(option(
                PRESETS.len(),
                t(cx, "settings-branch-custom"),
                custom_example,
            ));
            if self.custom {
                list = list.child(
                    v_flex()
                        .px_4()
                        .pb_3()
                        .pl(px(44.0))
                        .gap_1()
                        .child(Input::new(&self.format).small())
                        .child(div().text_xs().text_color(muted_fg).child(ta(
                            cx,
                            "settings-branch-format-hint",
                            [("key", "{key}".into()), ("title", "{title}".into())],
                        ))),
                );
            }
            v_flex()
                .gap_2()
                .child(
                    div()
                        .text_base()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(t(cx, "settings-tasks")),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(muted_fg)
                        .child(t(cx, "settings-tasks-about")),
                )
                .child(list)
                .child(self.render_prefixes(cx))
        }
    }
}
