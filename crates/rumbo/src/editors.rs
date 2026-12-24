//! Opening a repository in the person's code editor: which editors are
//! installed, and starting one on a folder.

use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;

/// An editor Rumbo knows how to open. Each system uses its own fields.
#[allow(dead_code)]
struct Known {
    /// Its command; also what the settings remember.
    id: &'static str,
    name: &'static str,
    /// Windows: where its command is when it is not in the `PATH`, inside a
    /// programs folder.
    windows: &'static str,
    /// macOS: the application's name.
    mac: &'static str,
}

const fn known(
    id: &'static str,
    name: &'static str,
    windows: &'static str,
    mac: &'static str,
) -> Known {
    Known {
        id,
        name,
        windows,
        mac,
    }
}

const KNOWN: [Known; 13] = [
    known(
        "code",
        "Visual Studio Code",
        "Microsoft VS Code/bin/code.cmd",
        "Visual Studio Code",
    ),
    known(
        "cursor",
        "Cursor",
        "cursor/resources/app/bin/cursor.cmd",
        "Cursor",
    ),
    known(
        "windsurf",
        "Windsurf",
        "Windsurf/bin/windsurf.cmd",
        "Windsurf",
    ),
    known("codium", "VSCodium", "VSCodium/bin/codium.cmd", "VSCodium"),
    known("zed", "Zed", "Zed/bin/zed.exe", "Zed"),
    known(
        "subl",
        "Sublime Text",
        "Sublime Text/subl.exe",
        "Sublime Text",
    ),
    known("idea", "IntelliJ IDEA", "", "IntelliJ IDEA"),
    known("webstorm", "WebStorm", "", "WebStorm"),
    known("pycharm", "PyCharm", "", "PyCharm"),
    known("phpstorm", "PhpStorm", "", "PhpStorm"),
    known("rustrover", "RustRover", "", "RustRover"),
    known("goland", "GoLand", "", "GoLand"),
    known("rider", "Rider", "", "Rider"),
];

/// An installed editor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Editor {
    pub id: &'static str,
    pub name: &'static str,
    /// Its command, or its application on macOS.
    program: PathBuf,
}

static FOUND: OnceLock<Vec<Editor>> = OnceLock::new();

/// Looks for the installed editors, once. Reads many folders: call it in
/// the background.
pub fn find() {
    FOUND.get_or_init(|| {
        KNOWN
            .iter()
            .filter_map(|k| {
                Some(Editor {
                    id: k.id,
                    name: k.name,
                    program: locate(k)?,
                })
            })
            .collect()
    });
}

/// The installed editors; empty until [`find`] ends.
pub fn installed() -> &'static [Editor] {
    FOUND.get().map(Vec::as_slice).unwrap_or_default()
}

/// The one to open: the person's choice while it is installed, else the
/// first.
pub fn preferred<'a>(editors: &'a [Editor], chosen: Option<&str>) -> Option<&'a Editor> {
    editors
        .iter()
        .find(|e| Some(e.id) == chosen)
        .or(editors.first())
}

#[cfg(target_os = "macos")]
fn locate(k: &Known) -> Option<PathBuf> {
    let app = format!("{}.app", k.mac);
    let home = std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Applications"));
    std::iter::once(PathBuf::from("/Applications"))
        .chain(home)
        .map(|dir| dir.join(&app))
        .find(|p| p.is_dir())
}

#[cfg(not(target_os = "macos"))]
fn locate(k: &Known) -> Option<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let in_path = in_folders(std::env::split_paths(&path), k.id);
    if !cfg!(windows) || k.windows.is_empty() {
        return in_path;
    }
    in_path.or_else(|| {
        let local = std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("Programs"));
        let shared = std::env::var_os("ProgramFiles").map(PathBuf::from);
        local
            .into_iter()
            .chain(shared)
            .map(|dir| dir.join(k.windows))
            .find(|p| p.is_file())
    })
}

/// The command `id` in the first folder that has it. Relative folders are
/// skipped: they would mean a program inside whatever folder is current.
fn in_folders(folders: impl Iterator<Item = PathBuf>, id: &str) -> Option<PathBuf> {
    let names: &[&str] = if cfg!(windows) {
        &[".exe", ".cmd", ".bat"]
    } else {
        &[""]
    };
    folders.filter(|f| f.is_absolute()).find_map(|folder| {
        names
            .iter()
            .map(|ext| folder.join(format!("{id}{ext}")))
            .find(|p| p.is_file())
    })
}

/// Where the command `id` is: in the `PATH`, or where installers for one
/// person leave it (an app opened from a menu may have a shorter `PATH`).
pub fn command(id: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" });
    let own = home.map(|h| PathBuf::from(h).join(".local/bin"));
    let shared = ["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from);
    in_folders(std::env::split_paths(&path).chain(own).chain(shared), id)
}

/// Opens `dir` in `editor`.
pub fn open(editor: &Editor, dir: &Path) -> io::Result<()> {
    let mut cmd;
    if cfg!(target_os = "macos") {
        cmd = Command::new("open");
        cmd.arg("-a").arg(&editor.program);
    } else {
        cmd = Command::new(&editor.program);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        // Its command is a script: no console window for it.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd.arg(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn editor(id: &'static str) -> Editor {
        Editor {
            id,
            name: id,
            program: id.into(),
        }
    }

    #[test]
    fn the_chosen_editor_while_installed() {
        let all = [editor("code"), editor("cursor")];
        assert_eq!(preferred(&all, None).unwrap().id, "code");
        assert_eq!(preferred(&all, Some("cursor")).unwrap().id, "cursor");
        assert_eq!(preferred(&all, Some("zed")).unwrap().id, "code");
        assert!(preferred(&[], Some("zed")).is_none());
    }

    #[test]
    fn commands_come_only_from_absolute_folders() {
        let dir = std::env::temp_dir().join(format!("rumbo-editors-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let name = if cfg!(windows) { "code.cmd" } else { "code" };
        std::fs::write(dir.join(name), "").unwrap();
        let folders = || [PathBuf::from("."), dir.clone()].into_iter();
        assert_eq!(in_folders(folders(), "code"), Some(dir.join(name)));
        assert_eq!(in_folders(folders(), "cursor"), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
