//! Opening the system's terminal in a folder.

use std::io;
use std::path::Path;
use std::process::{Command, Stdio};

/// Opens a terminal window whose working folder is `dir`.
pub fn open(dir: &Path) -> io::Result<()> {
    let mut last = io::Error::new(io::ErrorKind::NotFound, "no terminal found");
    for mut cmd in candidates(dir) {
        cmd.current_dir(dir)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        match cmd.spawn() {
            Ok(_) => return Ok(()),
            Err(e) => last = e,
        }
    }
    Err(last)
}

/// The terminals to try, in order.
#[cfg(target_os = "windows")]
fn candidates(dir: &Path) -> Vec<Command> {
    use std::os::windows::process::CommandExt as _;
    const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;
    // Windows Terminal, else PowerShell in a console of its own.
    let mut wt = Command::new("wt.exe");
    wt.arg("-d").arg(dir);
    let mut ps = Command::new("powershell.exe");
    ps.arg("-NoExit").creation_flags(CREATE_NEW_CONSOLE);
    let mut cmd = Command::new("cmd.exe");
    cmd.creation_flags(CREATE_NEW_CONSOLE);
    vec![wt, ps, cmd]
}

#[cfg(target_os = "macos")]
fn candidates(dir: &Path) -> Vec<Command> {
    let mut open = Command::new("open");
    open.args(["-a", "Terminal"]).arg(dir);
    vec![open]
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
fn candidates(dir: &Path) -> Vec<Command> {
    let with_flag = |program: &str, flag: &str| {
        let mut cmd = Command::new(program);
        cmd.arg(format!("{flag}={}", dir.display()));
        cmd
    };
    let mut list = Vec::new();
    // The person's chosen terminal first, then common ones; all of them
    // also start in the working folder set by `open`.
    if let Ok(term) = std::env::var("TERMINAL") {
        list.push(Command::new(term));
    }
    list.push(Command::new("x-terminal-emulator"));
    list.push(with_flag("gnome-terminal", "--working-directory"));
    list.push(with_flag("xfce4-terminal", "--working-directory"));
    let mut konsole = Command::new("konsole");
    konsole.arg("--workdir").arg(dir);
    list.push(konsole);
    for program in ["kitty", "alacritty", "wezterm", "foot", "xterm"] {
        list.push(Command::new(program));
    }
    list
}
