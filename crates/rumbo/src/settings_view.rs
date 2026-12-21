//! Settings: the theme and the language, shown in the app page.

use gpui_kit::component::button::Button;
use gpui_kit::component::{ActiveTheme as _, Selectable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::*;
use rumbo_config::ThemeChoice;
use rumbo_i18n::Lang;

use crate::state::{i18n, t};
use crate::workspace::Workspace;

pub fn body(workspace: &WeakEntity<Workspace>, cx: &App) -> impl IntoElement + use<> {
    {
        let muted_fg = cx.theme().muted_foreground;
        let current = workspace
            .upgrade()
            .map_or(ThemeChoice::System, |w| w.read(cx).theme());
        let lang = i18n(cx).lang();

        let themes = [
            (ThemeChoice::System, "settings-theme-system"),
            (ThemeChoice::Light, "settings-theme-light"),
            (ThemeChoice::Dark, "settings-theme-dark"),
        ]
        .map(|(choice, label)| {
            let workspace = workspace.clone();
            Button::new(label)
                .small()
                .outline()
                .label(t(cx, label))
                .selected(choice == current)
                .on_click(move |_, window, cx| {
                    workspace
                        .update(cx, |w, cx| w.set_theme(choice, window, cx))
                        .ok();
                })
        });
        // Each language is named in its own words.
        let langs = Lang::ALL.map(|l| {
            let workspace = workspace.clone();
            Button::new(l.code())
                .small()
                .outline()
                .label(match l {
                    Lang::Es => "Español",
                    Lang::En => "English",
                })
                .selected(l == lang)
                .on_click(move |_, _, cx| {
                    workspace.update(cx, |w, cx| w.set_language(l, cx)).ok();
                })
        });
        let row = |label: String, buttons: Vec<Button>| {
            v_flex()
                .gap_1p5()
                .child(div().text_sm().text_color(muted_fg).child(label))
                .child(h_flex().gap_2().children(buttons))
        };

        v_flex()
            .gap_5()
            .child(row(t(cx, "settings-theme"), themes.into()))
            .child(row(t(cx, "settings-language"), langs.into()))
    }
}
