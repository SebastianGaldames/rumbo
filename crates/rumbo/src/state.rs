//! App-wide state: UI strings and saved settings.

use std::rc::Rc;
use std::sync::OnceLock;
use std::time::Instant;

use gpui_kit::{App, Global};
use rumbo_config::Settings;
use rumbo_i18n::{FluentValue, I18n};

/// When the process started, for timing measurements.
pub static STARTED: OnceLock<Instant> = OnceLock::new();

/// The UI strings in the chosen language.
pub struct Strings(pub Rc<I18n>);
impl Global for Strings {}

/// Saved settings. Change them with [`update_settings`] so they are written
/// to disk.
pub struct Prefs(pub Settings);
impl Global for Prefs {}

pub fn i18n(cx: &App) -> Rc<I18n> {
    cx.global::<Strings>().0.clone()
}

/// A UI string.
pub fn t(cx: &App, id: &str) -> String {
    cx.global::<Strings>().0.t(id)
}

/// A UI string with arguments.
pub fn ta<'a>(
    cx: &App,
    id: &str,
    args: impl IntoIterator<Item = (&'a str, FluentValue<'a>)>,
) -> String {
    cx.global::<Strings>().0.t_args(id, args)
}

pub fn settings(cx: &App) -> &Settings {
    &cx.global::<Prefs>().0
}

/// Changes settings and saves them.
pub fn update_settings(cx: &mut App, f: impl FnOnce(&mut Settings)) {
    let prefs = cx.global_mut::<Prefs>();
    f(&mut prefs.0);
    if let Err(e) = prefs.0.save() {
        eprintln!("rumbo: could not save settings: {e}");
    }
}

/// Unix seconds now.
pub fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Writes a timing line to the file named by `RUMBO_TIMING`, if set.
pub fn log_timing(what: &str) {
    let Some(path) = std::env::var_os("RUMBO_TIMING") else {
        return;
    };
    let ms = STARTED
        .get()
        .map_or(0.0, |s| s.elapsed().as_secs_f64() * 1000.0);
    let line = format!("{what}: {ms:.0} ms after start\n");
    use std::io::Write as _;
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = file.write_all(line.as_bytes());
    }
}

/// A path for display, with the home folder shortened to `~`.
pub fn display_path(path: &std::path::Path) -> String {
    if let Some(home) = dirs_home()
        && let Ok(rest) = path.strip_prefix(&home)
    {
        return format!("~{}{}", std::path::MAIN_SEPARATOR, rest.display());
    }
    path.display().to_string()
}

fn dirs_home() -> Option<std::path::PathBuf> {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(Into::into)
}
