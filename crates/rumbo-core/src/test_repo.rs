//! Throwaway repositories for tests, built with the installed `git`.

use std::path::PathBuf;

use crate::write::run;

/// A repository in a fresh temporary folder, removed when dropped. Name,
/// email and signing are set in the repository itself, so the person's own
/// configuration does not matter.
pub struct TempRepo(pub PathBuf);

impl TempRepo {
    fn fresh_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "rumbo-core-{name}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    pub fn new(name: &str) -> Self {
        let repo = Self(Self::fresh_dir(name));
        repo.git(&["init", "--quiet", "--initial-branch=main"]);
        repo.configure();
        repo
    }

    /// An empty bare repository, to act as a remote reached by file path.
    pub fn bare(name: &str) -> Self {
        let repo = Self(Self::fresh_dir(name));
        repo.git(&["init", "--quiet", "--bare", "--initial-branch=main"]);
        repo
    }

    /// A clone of `remote` (its `origin`).
    pub fn clone_of(name: &str, remote: &TempRepo) -> Self {
        let dir = Self::fresh_dir(name);
        let remote_path = remote.0.to_string_lossy().into_owned();
        let target = dir.to_string_lossy().into_owned();
        run(
            &std::env::temp_dir(),
            &[
                "clone",
                "--quiet",
                "--config",
                "core.autocrlf=false",
                &remote_path,
                &target,
            ],
        )
        .unwrap_or_else(|e| panic!("clone failed: {e}"));
        let repo = Self(dir);
        repo.configure();
        repo
    }

    fn configure(&self) {
        for (key, value) in [
            ("user.name", "Test"),
            ("user.email", "test@example.com"),
            ("commit.gpgsign", "false"),
            ("tag.gpgsign", "false"),
            ("core.autocrlf", "false"),
            ("core.safecrlf", "false"),
            // Keep hooks of the person's global config out of the tests.
            ("core.hooksPath", ".git/hooks"),
            // Fixed behavior whatever the person's global config says.
            ("merge.conflictStyle", "merge"),
            ("pull.rebase", "false"),
            ("rebase.autoStash", "false"),
            ("push.default", "simple"),
            ("push.autoSetupRemote", "false"),
        ] {
            self.git(&["config", key, value]);
        }
    }

    pub fn git(&self, args: &[&str]) -> String {
        run(&self.0, args).unwrap_or_else(|e| panic!("git {args:?} failed: {e}"))
    }

    pub fn write(&self, file: &str, text: &str) {
        let path = self.0.join(file);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(path, text).unwrap();
    }

    pub fn read(&self, file: &str) -> String {
        std::fs::read_to_string(self.0.join(file)).unwrap()
    }

    /// Stages everything and commits.
    pub fn commit(&self, message: &str) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "--quiet", "--allow-empty", "-m", message]);
    }

    /// Stages everything and commits with a fixed author and commit date.
    pub fn commit_at(&self, message: &str, date: u64) {
        self.git(&["add", "-A"]);
        let date = format!("@{date} +0000");
        let output = std::process::Command::new("git")
            .arg("-C")
            .arg(&self.0)
            .args([
                "commit",
                "--quiet",
                "--allow-empty",
                "-m",
                message,
                "--date",
                &date,
            ])
            .env("GIT_COMMITTER_DATE", &date)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
    }

    pub fn current_branch(&self) -> String {
        self.git(&["branch", "--show-current"]).trim().to_string()
    }

    /// The staged content of a file.
    pub fn staged(&self, file: &str) -> String {
        self.git(&["show", &format!(":{file}")])
    }
}

impl Drop for TempRepo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
