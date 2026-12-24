//! The RON themes, "Glass" and "Dark Glass": the window lets through a
//! blurred view of what is behind it, as much as the person chooses.
//!
//! Only one layer is see-through: the window's own background, painted by
//! the toolkit's root from `tokens.background`. Rumbo's large surfaces paint
//! nothing over it ([`surface`]); `theme.background` itself stays solid, so
//! menus, dialogs and the large diff view are never glass. Where one reads
//! or writes at length ([`reading`]) it is solid too, unless the person
//! turned "Text first" off.

use gpui_kit::component::dialog::{AlertDialog, Dialog};
use gpui_kit::component::{ActiveTheme as _, Theme, ThemeMode, WindowExt as _};
use gpui_kit::*;
use rumbo_config::{RonTheme, Settings};

/// How solid the glass is until the person moves the slider, in percent.
const DEFAULT_OPACITY: u32 = 85;
/// The least with "Text first" off: less than this is a hole, not a window.
const LEAST: u32 = 20;
/// The contrast that text needs to be read with ease (WCAG AA).
const CONTRAST: f32 = 4.5;
/// How solid the reading places are with "Text first" off.
const READING: f32 = 0.4;

/// The glass in use for this run.
#[derive(Clone, Copy, Default)]
pub struct Glass {
    pub theme: Option<RonTheme>,
    opacity: Option<u32>,
    pub text_first: bool,
}
impl Global for Glass {}

impl Glass {
    pub fn of(settings: &Settings) -> Self {
        Self {
            theme: settings.ron_theme,
            opacity: settings.glass_opacity,
            text_first: !settings.glass_free,
        }
    }

    /// The least opacity to choose from.
    pub fn least(&self) -> u32 {
        match self.theme {
            Some(theme) if self.text_first => readable_from(is_dark(theme)),
            _ => LEAST,
        }
    }

    /// How solid the window is, in percent.
    pub fn opacity(&self) -> u32 {
        self.opacity
            .unwrap_or(DEFAULT_OPACITY)
            .clamp(self.least(), 100)
    }
}

pub fn is_dark(theme: RonTheme) -> bool {
    theme == RonTheme::DarkGlass
}

/// The glass in use; without a theme when the window is solid.
pub fn current(cx: &App) -> Glass {
    cx.try_global::<Glass>().copied().unwrap_or_default()
}

/// Loads the light or dark palette under the glass, if a RON theme is on.
pub fn load(cx: &mut App) -> bool {
    let Some(theme) = current(cx).theme else {
        return false;
    };
    let dark = is_dark(theme);
    let mode = if dark {
        ThemeMode::Dark
    } else {
        ThemeMode::Light
    };
    Theme::change(mode, None, cx);
    Theme::update(cx, |t| {
        t.colors.muted_foreground = muted_text(dark);
        t.colors.border = edge(dark);
    });
    tint(cx);
    true
}

/// Uses `glass` from now on, with the same theme: its opacity changed.
pub fn adjust(cx: &mut App) {
    let glass = Glass::of(crate::state::settings(cx));
    show(glass, cx);
}

/// Shows an opacity being chosen, without saving it.
pub fn preview(opacity: u32, cx: &mut App) {
    let glass = Glass {
        opacity: Some(opacity),
        ..current(cx)
    };
    show(glass, cx);
}

fn show(glass: Glass, cx: &mut App) {
    cx.set_global(glass);
    if glass.theme.is_some() {
        tint(cx);
    }
    cx.refresh_windows();
}

/// Paints the window's own background see-through. Only the token: the
/// color of the same name stays solid for everything else.
fn tint(cx: &mut App) {
    let opacity = current(cx).opacity() as f32 / 100.0;
    let theme = Theme::global_mut(cx);
    theme.tokens.background = theme.colors.background.opacity(opacity).into();
}

/// Has the system blur what is behind the window, or not.
pub fn dress(window: &mut Window, cx: &App) {
    window.set_background_appearance(if current(cx).theme.is_some() {
        WindowBackgroundAppearance::Blurred
    } else {
        WindowBackgroundAppearance::Opaque
    });
}

/// The background of a large surface lying right on the window: none with
/// glass, since the window's own shows.
pub fn surface(color: Hsla, cx: &App) -> Hsla {
    match current(cx).theme {
        Some(_) => transparent_black(),
        None => color,
    }
}

/// The background of a place to read or write at length: cards, code, the
/// commit message.
pub fn reading(color: Hsla, cx: &App) -> Hsla {
    let glass = current(cx);
    if glass.theme.is_some() && !glass.text_first {
        color.opacity(READING)
    } else {
        color
    }
}

/// Opens a dialog, always solid. Used instead of the toolkit's, whose
/// dialogs take the window's background.
pub fn open_dialog<F>(window: &mut Window, cx: &mut App, build: F)
where
    F: Fn(Dialog, &mut Window, &mut App) -> Dialog + 'static,
{
    window.open_dialog(cx, move |dialog, window, cx| {
        let bg = cx.theme().background;
        build(dialog, window, cx).bg(bg)
    });
}

/// [`open_dialog`] for a dialog with a question.
pub fn open_alert<F>(window: &mut Window, cx: &mut App, build: F)
where
    F: Fn(AlertDialog, &mut Window, &mut App) -> AlertDialog + 'static,
{
    window.open_alert_dialog(cx, move |alert, window, cx| {
        let bg = cx.theme().background;
        build(alert, window, cx).bg(bg)
    });
}

/// Secondary text over glass: stronger than on a solid window.
fn muted_text(dark: bool) -> Hsla {
    hsla(0.0, 0.0, if dark { 0.80 } else { 0.25 }, 1.0)
}

/// Lines between the panels, seen over any background.
fn edge(dark: bool) -> Hsla {
    if dark {
        hsla(0.0, 0.0, 1.0, 0.16)
    } else {
        hsla(0.0, 0.0, 0.0, 0.16)
    }
}

/// The least opacity, in percent, at which secondary text (the weakest) is
/// read with ease whatever is behind the window: at worst, all white behind
/// the dark glass or all black behind the light one.
fn readable_from(dark: bool) -> u32 {
    let text = muted_text(dark).l;
    let (tint, behind) = if dark { (0.04, 1.0) } else { (1.0, 0.0) };
    (LEAST..100)
        .find(|p| {
            let a = *p as f32 / 100.0;
            contrast(text, tint * a + behind * (1.0 - a)) >= CONTRAST
        })
        .unwrap_or(100)
}

/// WCAG contrast between two greys, each from 0 to 1.
fn contrast(a: f32, b: f32) -> f32 {
    let light = |v: f32| {
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    let (a, b) = (light(a) + 0.05, light(b) + 0.05);
    a.max(b) / a.min(b)
}

#[cfg(test)]
mod tests {
    // Not all of it: the toolkit has a `test` of its own.
    use super::{DEFAULT_OPACITY, Glass, LEAST, RonTheme, contrast};

    #[test]
    fn contrast_of_greys() {
        assert!((contrast(1.0, 0.0) - 21.0).abs() < 0.01);
        assert!((contrast(0.5, 0.5) - 1.0).abs() < 0.01);
    }

    #[test]
    fn text_first_keeps_text_readable_and_leaves_room_to_choose() {
        for theme in [RonTheme::Glass, RonTheme::DarkGlass] {
            let glass = |opacity, text_first| Glass {
                theme: Some(theme),
                opacity,
                text_first,
            };
            let least = glass(None, true).least();
            assert!((50..=80).contains(&least), "{theme:?}: {least}");
            // Asking for less gives the least that is readable.
            assert_eq!(glass(Some(10), true).opacity(), least);
            assert_eq!(glass(Some(10), false).opacity(), LEAST);
            assert_eq!(glass(Some(250), true).opacity(), 100);
            assert_eq!(glass(None, true).opacity(), DEFAULT_OPACITY);
        }
    }
}
