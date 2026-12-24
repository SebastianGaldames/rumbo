#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod about;
mod actions;
mod ai_page;
mod app_page;
mod board;
mod branch_prefix;
mod card_key;
mod changes;
mod compare;
mod conflicts;
mod detail;
mod diff_tools;
mod diff_view;
mod editors;
mod file_history;
mod github_picker;
mod glass;
mod graph_paint;
mod icons;
mod jira_account;
mod jira_link;
mod mcp;
mod open_in;
mod ops;
mod organize;
mod palette;
mod pr_form;
mod pr_panel;
mod pr_text;
mod repo_new;
mod repo_view;
mod run_panel;
mod settings_view;
mod shortcuts;
mod skeletons;
mod smooth;
mod splash;
mod split_panel;
mod start;
mod state;
mod suggest;
mod summary;
mod task_delete;
mod task_form;
mod task_links;
mod task_view;
mod terminal;
mod theme;
mod updater;
mod workspace;

use std::path::PathBuf;
use std::rc::Rc;
use std::time::Instant;

use gpui_kit::*;

use rumbo_config::{RonTheme, Settings, ThemeChoice};
use rumbo_i18n::{I18n, Lang};

use crate::state::{Prefs, STARTED, Strings};
use crate::workspace::Workspace;

fn main() {
    let _ = STARTED.set(Instant::now());
    // A repository or a folder of repositories to open right away.
    let open = std::env::args_os().nth(1).map(PathBuf::from);
    let is = |arg: &str| open.as_deref().is_some_and(|o| o.as_os_str() == arg);
    // Started by the person's AI: no window, only answers.
    if is(mcp::SERVE) {
        return mcp::serve();
    }
    // Started by that server, to ask the person.
    let (approve, notice) = (is(mcp::APPROVE), is(mcp::NOTICE));
    let mut plan = None;
    if approve || notice {
        plan = if approve {
            mcp::approve::read_plan()
        } else {
            mcp::read_line()
        };
        if plan.is_none() {
            return;
        }
    }

    gpui_kit::application()
        .with_assets(icons::AppAssets)
        .run(move |cx| {
            gpui_kit::init(cx);
            actions::bind_keys(cx);
            // On macOS too: without its window Rumbo has nothing to show,
            // and nothing would open it again.
            cx.set_quit_mode(QuitMode::LastWindowClosed);
            // A downloaded update installs as Rumbo closes.
            if !approve && !notice {
                cx.on_app_quit(|cx| {
                    updater::install_on_quit(cx);
                    async {}
                })
                .detach();
            }

            let settings = Settings::load();
            // RUMBO_LANG=en|es and RUMBO_THEME=light|dark|glass|dark-glass
            // override the saved choice for this run only.
            let lang = std::env::var("RUMBO_LANG")
                .ok()
                .as_deref()
                .or(settings.language.as_deref())
                .and_then(Lang::from_code)
                .unwrap_or_else(Lang::from_system);
            let mut glass = glass::Glass::of(&settings);
            let mut theme = settings.theme;
            match std::env::var("RUMBO_THEME").as_deref() {
                Ok("light") => (theme, glass.theme) = (ThemeChoice::Light, None),
                Ok("dark") => (theme, glass.theme) = (ThemeChoice::Dark, None),
                Ok("glass") => glass.theme = Some(RonTheme::Glass),
                Ok("dark-glass") => glass.theme = Some(RonTheme::DarkGlass),
                _ => {}
            }
            // The small windows for the AI are always solid: light or dark
            // like the glass.
            if approve || notice {
                theme = match glass.theme {
                    Some(RonTheme::Glass) => ThemeChoice::Light,
                    Some(RonTheme::DarkGlass) => ThemeChoice::Dark,
                    None => theme,
                };
            } else {
                cx.set_global(glass);
            }
            cx.set_global(Strings(Rc::new(I18n::new(lang))));
            cx.set_global(Prefs(settings));
            if let Some(plan) = plan {
                return if approve {
                    mcp::approve::open(plan, theme, cx)
                } else {
                    mcp::notice::open(plan, theme, cx)
                };
            }

            let bounds = Bounds::centered(None, size(px(1360.0), px(860.0)), cx);
            // The top bar draws the title bar itself (window buttons included on
            // Windows), so the window keeps the app's colors edge to edge. On
            // macOS the system buttons stay; on Linux the window manager's
            // title bar stays unless it grants client-side decorations.
            let mut options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(720.0), px(480.0))),
                ..component::TitleBar::window_options()
            };
            // macOS draws its window buttons at a fixed spot: centered in
            // Rumbo's taller top bar, so they sit beside the Rumbo button
            // instead of over it.
            if cfg!(target_os = "macos") {
                let light = 16.0;
                let y = (workspace::TITLE_BAR_HEIGHT - light) / 2.0;
                options.titlebar = Some(TitlebarOptions {
                    traffic_light_position: Some(point(px(16.0), px(y))),
                    ..component::TitleBar::title_bar_options()
                });
            }
            // The logo first; once it is on screen, the main window. The
            // logo closes when the main window has drawn its first frame.
            // Without the logo (it could not open), the main window opens
            // anyway.
            let main = Rc::new(std::cell::RefCell::new(Some((options, open))));
            let later = main.clone();
            let splash = cx.open_window(splash::options(cx), move |window, cx| {
                workspace::apply_theme(theme, window, cx);
                window.on_next_frame(move |window, cx| {
                    if let Some((options, open)) = later.borrow_mut().take() {
                        open_main(options, theme, open, Some(window.window_handle()), cx);
                    }
                });
                cx.new(|_| splash::Splash)
            });
            cx.spawn(async move |cx| {
                if splash.await.is_err()
                    && let Some((options, open)) = main.borrow_mut().take()
                {
                    cx.update(|cx| open_main(options, theme, open, None, cx));
                }
            })
            .detach();
        });
}

/// Opens the main window; `splash` closes once it has drawn its first frame.
fn open_main(
    options: WindowOptions,
    theme: ThemeChoice,
    open: Option<PathBuf>,
    splash: Option<AnyWindowHandle>,
    cx: &mut App,
) {
    gpui_kit::open_window(options, cx, move |window, cx| {
        if let Some(splash) = splash {
            window.on_next_frame(move |_, cx| {
                splash
                    .update(cx, |_, window, _| window.remove_window())
                    .ok();
            });
        }
        // Once it is on screen: the question about updates (only the first
        // time), then the check, if they are on.
        window.on_next_frame(|window, cx| {
            updater::ask_once(window, cx);
            updater::check(window.window_handle(), cx);
        });
        cx.new(|cx| Workspace::new(theme, open, window, cx))
    })
    .detach_and_log_err(cx);
}
