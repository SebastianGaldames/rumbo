//! Getting a repository to open: cloning one from an address, or creating a
//! new one. Both run the installed `git`, so its credentials, SSH keys and
//! config (such as `init.defaultBranch`) keep working.

use std::path::{Path, PathBuf};

use crate::Error;
use crate::sync::Progress;
use crate::write::{check, run, run_progress_as};

/// Why a folder cannot receive a new repository.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetProblem {
    /// The folder name is empty or has characters a folder cannot have.
    InvalidName,
    /// The parent folder does not exist.
    NoParent,
    /// The folder exists and has files in it (cloning needs an empty one).
    NotEmpty,
    /// The folder is already a repository (creating one).
    AlreadyRepo,
}

/// The folder a repository at `url` would be cloned into, as git names it:
/// the last part of the address without `.git`. Works for HTTPS, SSH
/// (`git@host:owner/name.git`) and local paths.
pub fn folder_name(url: &str) -> Option<String> {
    let url = url.trim().trim_end_matches(['/', '\\']);
    let url = url.strip_suffix(".git").unwrap_or(url);
    let url = url.trim_end_matches(['/', '\\']);
    let last = url.rsplit(['/', '\\', ':']).next()?.trim();
    (valid_folder_name(last)).then(|| last.to_string())
}

/// Whether `name` can be a single folder name on every system.
pub fn valid_folder_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && name.trim() == name
        && !name.ends_with('.')
        && !name
            .chars()
            .any(|c| c.is_control() || "<>:\"/\\|?*".contains(c))
}

fn is_empty_dir(path: &Path) -> bool {
    std::fs::read_dir(path).is_ok_and(|mut d| d.next().is_none())
}

/// Checks that a repository can be cloned into `parent/name`.
pub fn check_clone_target(parent: &Path, name: &str) -> Result<(), TargetProblem> {
    if !valid_folder_name(name) {
        return Err(TargetProblem::InvalidName);
    }
    if !parent.is_dir() {
        return Err(TargetProblem::NoParent);
    }
    let target = parent.join(name);
    if target.exists() && !is_empty_dir(&target) {
        return Err(TargetProblem::NotEmpty);
    }
    Ok(())
}

/// Checks that a repository can be created in `parent/name` (a new folder,
/// or an existing one that is not a repository yet).
pub fn check_init_target(parent: &Path, name: &str) -> Result<(), TargetProblem> {
    if !valid_folder_name(name) {
        return Err(TargetProblem::InvalidName);
    }
    if !parent.is_dir() {
        return Err(TargetProblem::NoParent);
    }
    if parent.join(name).join(".git").exists() {
        return Err(TargetProblem::AlreadyRepo);
    }
    Ok(())
}

/// Clones `url` into `parent/name` and returns the new repository's folder.
/// `progress` receives git's progress lines (in English). If git fails it
/// removes the folder it made, so trying again works.
pub fn clone(
    url: &str,
    logins: &[String],
    parent: &Path,
    name: &str,
    progress: Progress<'_>,
) -> Result<PathBuf, Error> {
    if let Err(problem) = check_clone_target(parent, name) {
        return Err(Error::Git(format!("cannot clone into {name}: {problem:?}")));
    }
    // `--` so an address starting with a dash is never read as an option.
    let args = ["clone", "--progress", "--", url.trim(), name];
    // Signed in with the connected account for the repository (see
    // `git_auth`); when git refuses it, again with the person's own login.
    let auth = crate::git_auth::for_url(url, logins, false);
    let mut output = run_progress_as(parent, &args, auth.as_ref(), progress)?;
    if !output.success && auth.is_some() && !parent.join(name).exists() {
        crate::git_auth::forget(url);
        output = run_progress_as(parent, &args, None, progress)?;
    }
    check(output)?;
    Ok(parent.join(name))
}

/// Creates a repository in `parent/name` (making the folder if needed) and
/// returns its folder. The first branch is named by the person's
/// `init.defaultBranch`, or `main` when they have not set one.
pub fn init(parent: &Path, name: &str) -> Result<PathBuf, Error> {
    if let Err(problem) = check_init_target(parent, name) {
        return Err(Error::Git(format!("cannot create in {name}: {problem:?}")));
    }
    let target = parent.join(name);
    std::fs::create_dir_all(&target).map_err(|e| Error::Git(e.to_string()))?;
    let configured = run(&target, &["config", "--get", "init.defaultBranch"])
        .is_ok_and(|b| !b.trim().is_empty());
    if configured {
        run(&target, &["init"])?;
    } else {
        run(&target, &["init", "--initial-branch=main"])?;
    }
    Ok(target)
}

/// Points a new repository's `origin` at `url` (a repository just made on
/// GitHub, say).
pub fn add_origin(repo: &Path, url: &str) -> Result<(), Error> {
    run(repo, &["remote", "add", "origin", url.trim()])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_repo::TempRepo;

    /// An empty temporary folder, removed when dropped.
    struct TempDir(PathBuf);
    impl TempDir {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "rumbo-setup-{tag}-{}-{:?}",
                std::process::id(),
                std::thread::current().id()
            ));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
        fn path(&self) -> &Path {
            &self.0
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn folder_names_from_addresses() {
        let name = |u| folder_name(u);
        assert_eq!(
            name("https://github.com/owner/rumbo.git").as_deref(),
            Some("rumbo")
        );
        assert_eq!(
            name("https://github.com/owner/rumbo").as_deref(),
            Some("rumbo")
        );
        assert_eq!(
            name("https://github.com/owner/rumbo/").as_deref(),
            Some("rumbo")
        );
        assert_eq!(
            name("git@github.com:owner/my-app.git").as_deref(),
            Some("my-app")
        );
        assert_eq!(name("git@host:solo.git").as_deref(), Some("solo"));
        assert_eq!(name("ssh://git@host:2222/a/b.git").as_deref(), Some("b"));
        assert_eq!(name("C:\\work\\thing").as_deref(), Some("thing"));
        assert_eq!(name("  /srv/git/lib.git  ").as_deref(), Some("lib"));
        assert_eq!(name(""), None);
        assert_eq!(name("https://"), None);
    }

    #[test]
    fn folder_name_rules() {
        assert!(valid_folder_name("rumbo"));
        assert!(valid_folder_name("my app"));
        assert!(!valid_folder_name(""));
        assert!(!valid_folder_name(".."));
        assert!(!valid_folder_name("a/b"));
        assert!(!valid_folder_name("a:b"));
        assert!(!valid_folder_name(" padded"));
        assert!(!valid_folder_name("dot."));
    }

    #[test]
    fn targets_are_checked() {
        let dir = TempDir::new("targets");
        let p = dir.path();
        assert_eq!(check_clone_target(p, "new"), Ok(()));
        std::fs::create_dir(p.join("empty")).unwrap();
        assert_eq!(check_clone_target(p, "empty"), Ok(()));
        std::fs::create_dir(p.join("full")).unwrap();
        std::fs::write(p.join("full/a.txt"), "x").unwrap();
        assert_eq!(check_clone_target(p, "full"), Err(TargetProblem::NotEmpty));
        assert_eq!(check_init_target(p, "full"), Ok(()));
        assert_eq!(
            check_clone_target(&p.join("missing"), "x"),
            Err(TargetProblem::NoParent)
        );
        assert_eq!(
            check_clone_target(p, "a?b"),
            Err(TargetProblem::InvalidName)
        );
    }

    #[test]
    fn creates_a_repository() {
        let dir = TempDir::new("init");
        let repo = init(dir.path(), "fresh").unwrap();
        assert!(repo.join(".git").is_dir());
        let head = std::fs::read_to_string(repo.join(".git/HEAD")).unwrap();
        let configured = run(&repo, &["config", "--get", "init.defaultBranch"])
            .map(|b| b.trim().to_string())
            .unwrap_or_default();
        let expected = if configured.is_empty() {
            "main".to_string()
        } else {
            configured
        };
        assert_eq!(head.trim(), format!("ref: refs/heads/{expected}"));
        assert_eq!(
            check_init_target(dir.path(), "fresh"),
            Err(TargetProblem::AlreadyRepo)
        );
        assert!(init(dir.path(), "fresh").is_err());
    }

    #[test]
    fn clones_a_local_repository() {
        let source = TempRepo::new("clone-source");
        source.write("a.txt", "hello\n");
        source.commit("first");
        let dir = TempDir::new("clone");
        let lines = std::sync::Mutex::new(Vec::new());
        let url = source.0.to_string_lossy().into_owned();
        let name = folder_name(&url).unwrap();
        let repo = clone(&url, &[], dir.path(), &name, &|l| {
            lines.lock().unwrap().push(l.to_string())
        })
        .unwrap();
        // Line endings follow the person's `core.autocrlf`.
        let text = std::fs::read_to_string(repo.join("a.txt")).unwrap();
        assert_eq!(text.trim_end(), "hello");
        // A second clone into the same, now full, folder is refused.
        assert!(clone(&url, &[], dir.path(), &name, &|_| {}).is_err());
    }

    #[test]
    fn failed_clone_leaves_no_folder() {
        let dir = TempDir::new("clone-fail");
        let missing = dir.path().join("nothing-here");
        let url = missing.to_string_lossy().into_owned();
        assert!(clone(&url, &[], dir.path(), "copy", &|_| {}).is_err());
        assert!(!dir.path().join("copy").exists());
    }
}
