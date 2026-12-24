//! Rumbo updating itself, only after the person agrees (asked once, then a
//! switch in the settings).
//!
//! When Rumbo opens, it asks GitHub for the latest release's manifest
//! (`latest.json`, made by the release workflow). If there is a newer
//! version for this system, it downloads it in the background; the download
//! is refused unless it carries a valid signature made with the project's
//! key ([`PUBKEY`]). The new version is installed when Rumbo closes, or right
//! away with "Restart to update". Nothing about the person is sent: it is
//! one request for a public file.
//!
//! Only copies that can replace themselves update: the Windows installer
//! (.exe), the macOS app and the Linux AppImage. A build from source, the
//! .msi and the .deb/.rpm packages (updated by the system's package
//! manager) never check.

use std::sync::Arc;

use cargo_packager_updater::semver::Version;
use cargo_packager_updater::url::Url;
use cargo_packager_updater::{
    Config, Update, UpdaterBuilder, WindowsConfig, WindowsUpdateInstallMode,
};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::{Sizable as _, WindowExt as _};
use gpui_kit::*;

use crate::state::{settings, t, ta, update_settings};

/// The public half of the key the releases are signed with.
const PUBKEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IEU3MzEyNDVFMDFFODYzRTYKUldUbVkrZ0JYaVF4NTE4aDlScEJwUEx4UjltOGhQVExWSkNsUzl2T3U0eUNCZUVMQU0ybXZpaHEK";

/// The manifest of the latest published release (drafts are not "latest").
const ENDPOINT: &str =
    "https://github.com/SebastianGaldames/rumbo/releases/latest/download/latest.json";

/// Where an update stands.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum Status {
    /// Not checked (off, or this copy cannot update itself).
    #[default]
    Idle,
    Checking,
    UpToDate,
    /// Downloading this version.
    Downloading(String),
    /// This version is downloaded and checked: it installs on close.
    Ready(String),
    Failed(String),
}

/// A downloaded, verified update waiting to be installed.
struct Pending {
    update: Update,
    bytes: Vec<u8>,
}

#[derive(Default)]
pub struct Updates {
    pub status: Status,
    pending: Option<Arc<Pending>>,
}

impl Global for Updates {}

pub fn status(cx: &App) -> Status {
    cx.try_global::<Updates>()
        .map(|u| u.status.clone())
        .unwrap_or_default()
}

fn set_status(cx: &mut App, status: Status) {
    cx.default_global::<Updates>().status = status;
    cx.refresh_windows();
}

/// Whether this copy can replace itself (see the module's notes).
/// `RUMBO_UPDATE_ENDPOINT=<url>` makes any copy check that address instead,
/// for testing.
pub fn can_update() -> bool {
    if std::env::var_os("RUMBO_UPDATE_ENDPOINT").is_some() {
        return true;
    }
    if cfg!(debug_assertions) {
        return false;
    }
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    if cfg!(target_os = "windows") {
        // The .exe installer installs for the current user, under the
        // local app data folder; the .msi goes elsewhere.
        dirs_local().is_some_and(|local| exe.starts_with(local))
    } else if cfg!(target_os = "macos") {
        exe.to_string_lossy().contains(".app/Contents/MacOS/")
    } else {
        std::env::var_os("APPIMAGE").is_some()
    }
}

fn dirs_local() -> Option<std::path::PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(std::path::PathBuf::from)
}

fn endpoint() -> Option<Url> {
    let url = std::env::var("RUMBO_UPDATE_ENDPOINT").unwrap_or_else(|_| ENDPOINT.to_string());
    Url::parse(&url).ok()
}

/// Checks for a newer version and downloads it, in the background, when the
/// person turned updates on and this copy can update itself. When it is
/// ready, `window` shows a note with "Restart to update".
pub fn check(window: AnyWindowHandle, cx: &mut App) {
    if settings(cx).auto_update != Some(true) || !can_update() {
        return;
    }
    if matches!(
        status(cx),
        Status::Checking | Status::Downloading(_) | Status::Ready(_)
    ) {
        return;
    }
    let Some(endpoint) = endpoint() else {
        return;
    };
    let Ok(current) = Version::parse(env!("CARGO_PKG_VERSION")) else {
        return;
    };
    set_status(cx, Status::Checking);
    cx.spawn(async move |cx| {
        let config = Config {
            endpoints: vec![endpoint],
            pubkey: PUBKEY.to_string(),
            windows: None,
        };
        let found = cx
            .background_executor()
            .spawn(async move {
                UpdaterBuilder::new(current, config)
                    .build()
                    .and_then(|u| u.check())
                    .map_err(|e| e.to_string())
            })
            .await;
        let update = match found {
            Ok(Some(update)) => update,
            Ok(None) => {
                cx.update(|cx| set_status(cx, Status::UpToDate));
                return;
            }
            Err(e) => {
                cx.update(|cx| set_status(cx, Status::Failed(e)));
                return;
            }
        };
        let version = update.version.clone();
        cx.update(|cx| set_status(cx, Status::Downloading(version.clone())));
        let downloaded = cx
            .background_executor()
            .spawn(async move {
                // Refused unless the signature matches `PUBKEY`.
                update
                    .download()
                    .map(|bytes| Pending { update, bytes })
                    .map_err(|e| e.to_string())
            })
            .await;
        cx.update(|cx| match downloaded {
            Ok(pending) => {
                // Turned off while it was downloading.
                if settings(cx).auto_update != Some(true) {
                    return;
                }
                let updates = cx.default_global::<Updates>();
                updates.pending = Some(Arc::new(pending));
                updates.status = Status::Ready(version.clone());
                cx.refresh_windows();
                window
                    .update(cx, |_, window, cx| notify_ready(&version, window, cx))
                    .ok();
            }
            Err(e) => set_status(cx, Status::Failed(e)),
        });
    })
    .detach();
}

/// Installs the downloaded update. `restart`: open Rumbo again afterwards
/// (from "Restart to update"); otherwise quietly, as Rumbo closes. On
/// Windows the installer takes over and this process ends.
fn install(cx: &mut App, restart: bool) -> bool {
    let Some(pending) = cx.try_global::<Updates>().and_then(|u| u.pending.clone()) else {
        return false;
    };
    let mut update = pending.update.clone();
    update.config.windows = Some(if restart {
        // A progress bar, then Rumbo opens again.
        WindowsConfig {
            install_mode: Some(WindowsUpdateInstallMode::Passive),
            installer_args: None,
        }
    } else {
        // Silent, and Rumbo stays closed.
        WindowsConfig {
            install_mode: Some(WindowsUpdateInstallMode::BasicUi),
            installer_args: Some(vec!["/S".into()]),
        }
    });
    if let Err(e) = update.install(pending.bytes.clone()) {
        set_status(cx, Status::Failed(e.to_string()));
        return false;
    }
    cx.default_global::<Updates>().pending = None;
    true
}

/// "Restart to update": installs now and opens the new version.
pub fn restart_now(cx: &mut App) {
    if !install(cx, true) {
        return;
    }
    // Windows ended the process above; elsewhere the files were replaced:
    // start the new copy and close this one.
    relaunch();
    cx.quit();
}

/// Installs a waiting update while Rumbo closes.
pub fn install_on_quit(cx: &mut App) {
    install(cx, false);
}

fn relaunch() {
    if let Some(appimage) = std::env::var_os("APPIMAGE") {
        let _ = std::process::Command::new(appimage).spawn();
        return;
    }
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    if cfg!(target_os = "macos")
        && let Some(bundle) = exe
            .ancestors()
            .find(|p| p.extension().is_some_and(|e| e == "app"))
    {
        let _ = std::process::Command::new("open")
            .arg("-n")
            .arg(bundle)
            .spawn();
        return;
    }
    let _ = std::process::Command::new(exe).spawn();
}

/// The note that a new version is ready.
fn notify_ready(version: &str, window: &mut Window, cx: &mut App) {
    let message = ta(
        cx,
        "update-ready",
        [("version", version.to_string().into())],
    );
    let label = t(cx, "update-restart");
    let note = Notification::info(message).action(move |_, _, _| {
        Button::new("update-restart")
            .small()
            .primary()
            .label(label.clone())
            .on_click(|_, _, cx| restart_now(cx))
    });
    window.push_notification(note, cx);
}

/// Asks once, the first time Rumbo opens where it can update itself,
/// whether it may. The answer is kept (and can be changed in the settings);
/// closing the question without answering asks again next time.
pub fn ask_once(window: &mut Window, cx: &mut App) {
    if settings(cx).auto_update.is_some() || !can_update() {
        return;
    }
    let (title, body) = (t(cx, "update-ask-title"), t(cx, "update-ask-body"));
    let (yes, no) = (t(cx, "update-ask-yes"), t(cx, "update-ask-no"));
    let handle = window.window_handle();
    crate::glass::open_alert(window, cx, move |alert, _, _| {
        alert
            .width(px(480.0))
            .title(SharedString::from(title.clone()))
            .description(SharedString::from(body.clone()))
            .confirm()
            .ok_text(yes.clone())
            .cancel_text(no.clone())
            .on_ok(move |_, _, cx| {
                set_enabled(true, handle, cx);
                true
            })
            .on_cancel(move |_, _, cx| {
                set_enabled(false, handle, cx);
                true
            })
    });
}

/// Turns updates on or off (the question, or the settings); on checks now.
pub fn set_enabled(on: bool, window: AnyWindowHandle, cx: &mut App) {
    update_settings(cx, |s| s.auto_update = Some(on));
    if on {
        check(window, cx);
    } else {
        // One already downloaded must not install on close either.
        cx.default_global::<Updates>().pending = None;
        set_status(cx, Status::Idle);
    }
}

/// Whether a downloaded version waits to be installed.
pub fn ready(cx: &App) -> bool {
    matches!(status(cx), Status::Ready(_))
}

/// For the settings: the version running.
pub fn current_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}
