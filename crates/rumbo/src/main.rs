#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod about;
mod actions;
mod app_page;
mod changes;
mod compare;
mod conflicts;
mod detail;
mod diff_tools;
mod diff_view;
mod file_history;
mod github_picker;
mod graph_paint;
mod icons;
mod ops;
mod palette;
mod pr_form;
mod pr_panel;
mod pr_text;
mod repo_new;
mod repo_view;
mod settings_view;
mod shortcuts;
mod start;
mod state;
mod summary;
mod theme;
mod workspace;

use std::path::PathBuf;
use std::rc::Rc;
use std::time::Instant;

use gpui_kit::*;

use rumbo_config::{Settings, ThemeChoice};
use rumbo_i18n::{I18n, Lang};

use crate::state::{Prefs, STARTED, Strings};
use crate::workspace::Workspace;

fn main() {
    let _ = STARTED.set(Instant::now());
    // A repository or a folder of repositories to open right away.
    let open = std::env::args_os().nth(1).map(PathBuf::from);

    gpui_kit::application()
        .with_assets(icons::AppAssets)
        .run(move |cx| {
            gpui_kit::init(cx);
            actions::bind_keys(cx);

            let settings = Settings::load();
            // RUMBO_LANG=en|es and RUMBO_THEME=light|dark override the saved
            // choice for this run only.
            let lang = std::env::var("RUMBO_LANG")
                .ok()
                .as_deref()
                .or(settings.language.as_deref())
                .and_then(Lang::from_code)
                .unwrap_or_else(Lang::from_system);
            let theme = match std::env::var("RUMBO_THEME").as_deref() {
                Ok("light") => ThemeChoice::Light,
                Ok("dark") => ThemeChoice::Dark,
                _ => settings.theme,
            };
            cx.set_global(Strings(Rc::new(I18n::new(lang))));
            cx.set_global(Prefs(settings));

            let bounds = Bounds::centered(None, size(px(1360.0), px(860.0)), cx);
            // The top bar draws the title bar itself (window buttons included on
            // Windows), so the window keeps the app's colors edge to edge. On
            // macOS the system buttons stay; on Linux the window manager's
            // title bar stays unless it grants client-side decorations.
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(720.0), px(480.0))),
                ..component::TitleBar::window_options()
            };
            gpui_kit::open_window(options, cx, move |window, cx| {
                cx.new(|cx| Workspace::new(theme, open, window, cx))
            })
            .detach_and_log_err(cx);
        });
}
