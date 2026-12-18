//! Notices file changes made outside Rumbo (another editor, the terminal) so
//! the view refreshes on its own.
//!
//! Events are grouped: the callback runs once the files have been quiet for a
//! moment, and says whether branches moved or only files changed.

use std::path::{Component, Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use notify::{RecursiveMode, Watcher as _};

use crate::Error;

/// How long files must stay quiet before the callback runs.
pub const QUIET: Duration = Duration::from_millis(300);
/// The callback runs at least this often while files keep changing.
pub const MAX_WAIT: Duration = Duration::from_secs(2);

/// What changed since the last callback.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Changes {
    /// Branches, tags or the checked out commit moved: history must be read
    /// again.
    pub refs: bool,
    /// Files in the working folder or the index changed: only the status must
    /// be read again.
    pub files: bool,
}

impl Changes {
    pub fn any(self) -> bool {
        self.refs || self.files
    }

    fn add(&mut self, other: Changes) {
        self.refs |= other.refs;
        self.files |= other.files;
    }
}

/// Folders in the working folder whose changes never matter to the view.
const NOISE: [&str; 3] = ["target", "node_modules", ".DS_Store"];

/// What a change to `path` means. `git_dir` is the repository's `.git`
/// folder and `workdir` its working folder.
pub fn classify(path: &Path, workdir: &Path, git_dir: &Path) -> Changes {
    if let Ok(rel) = path.strip_prefix(git_dir) {
        let parts: Vec<String> = rel
            .components()
            .filter_map(|c| match c {
                Component::Normal(s) => Some(s.to_string_lossy().into_owned()),
                _ => None,
            })
            .collect();
        let Some(first) = parts.first() else {
            return Changes::default();
        };
        if parts.last().is_some_and(|p| p.ends_with(".lock")) {
            return Changes::default();
        }
        return match first.as_str() {
            "HEAD" | "packed-refs" | "refs" | "MERGE_HEAD" | "ORIG_HEAD" | "FETCH_HEAD"
            | "CHERRY_PICK_HEAD" | "REVERT_HEAD" | "rebase-merge" | "rebase-apply" => Changes {
                refs: true,
                files: false,
            },
            "index" => Changes {
                refs: false,
                files: true,
            },
            _ => Changes::default(),
        };
    }
    if let Ok(rel) = path.strip_prefix(workdir) {
        let noisy = rel.components().any(|c| match c {
            Component::Normal(s) => NOISE.iter().any(|n| s == *n),
            _ => false,
        });
        if !noisy && rel.components().next().is_some() {
            return Changes {
                refs: false,
                files: true,
            };
        }
    }
    Changes::default()
}

/// Keeps watching while alive. Dropping it stops the watch.
pub struct RepoWatcher {
    _watcher: notify::RecommendedWatcher,
}

/// Watches the repository whose working folder is `workdir` and whose Git
/// folder is `git_dir`. `on_change` runs on a background thread.
pub fn watch(
    workdir: &Path,
    git_dir: &Path,
    on_change: impl Fn(Changes) + Send + 'static,
) -> Result<RepoWatcher, Error> {
    let fail = |e: notify::Error| Error::Read(e.to_string());
    let (tx, rx) = mpsc::channel::<notify::Result<notify::Event>>();
    let mut watcher = notify::recommended_watcher(tx).map_err(fail)?;
    watcher
        .watch(workdir, RecursiveMode::Recursive)
        .map_err(fail)?;
    if !git_dir.starts_with(workdir) {
        watcher
            .watch(git_dir, RecursiveMode::Recursive)
            .map_err(fail)?;
    }
    let workdir: PathBuf = workdir.to_path_buf();
    let git_dir: PathBuf = git_dir.to_path_buf();
    std::thread::Builder::new()
        .name("rumbo-watch".into())
        .spawn(move || debounce(rx, &workdir, &git_dir, on_change))
        .map_err(|e| Error::Read(e.to_string()))?;
    Ok(RepoWatcher { _watcher: watcher })
}

fn debounce(
    rx: mpsc::Receiver<notify::Result<notify::Event>>,
    workdir: &Path,
    git_dir: &Path,
    on_change: impl Fn(Changes),
) {
    let event_changes = |event: notify::Result<notify::Event>| {
        let mut changes = Changes::default();
        if let Ok(event) = event
            && !event.kind.is_access()
        {
            for path in &event.paths {
                changes.add(classify(path, workdir, git_dir));
            }
        }
        changes
    };
    // Ends when the watcher is dropped and the channel closes.
    while let Ok(event) = rx.recv() {
        let mut pending = event_changes(event);
        if !pending.any() {
            continue;
        }
        let started = Instant::now();
        loop {
            let left = MAX_WAIT.saturating_sub(started.elapsed());
            if left.is_zero() {
                break;
            }
            match rx.recv_timeout(QUIET.min(left)) {
                Ok(event) => pending.add(event_changes(event)),
                Err(mpsc::RecvTimeoutError::Timeout) => break,
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
            }
        }
        on_change(pending);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const REFS: Changes = Changes {
        refs: true,
        files: false,
    };
    const FILES: Changes = Changes {
        refs: false,
        files: true,
    };

    #[test]
    fn classifies_git_and_work_files() {
        let work = Path::new("/r");
        let git = Path::new("/r/.git");
        let c = |p: &str| classify(Path::new(p), work, git);
        assert_eq!(c("/r/.git/HEAD"), REFS);
        assert_eq!(c("/r/.git/refs/heads/main"), REFS);
        assert_eq!(c("/r/.git/packed-refs"), REFS);
        assert_eq!(c("/r/.git/index"), FILES);
        assert_eq!(c("/r/.git/index.lock"), Changes::default());
        assert_eq!(c("/r/.git/refs/heads/main.lock"), Changes::default());
        assert_eq!(c("/r/.git/objects/ab/cdef"), Changes::default());
        assert_eq!(c("/r/.git/logs/HEAD"), Changes::default());
        assert_eq!(c("/r/src/main.rs"), FILES);
        assert_eq!(c("/r/target/debug/x"), Changes::default());
        assert_eq!(c("/r/web/node_modules/a.js"), Changes::default());
        assert_eq!(c("/r"), Changes::default());
        assert_eq!(c("/elsewhere/file"), Changes::default());
    }

    #[test]
    fn notices_a_new_file() {
        let dir = std::env::temp_dir().join(format!("rumbo-watch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".git")).unwrap();
        let (tx, rx) = mpsc::channel();
        let watcher = watch(&dir, &dir.join(".git"), move |c| {
            let _ = tx.send(c);
        })
        .unwrap();
        std::thread::sleep(Duration::from_millis(100));
        std::fs::write(dir.join("hello.txt"), "hi").unwrap();
        let got = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(got.files);
        assert!(!got.refs);
        drop(watcher);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
