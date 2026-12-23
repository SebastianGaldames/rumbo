//! Runs the installed `git`, so user config, credentials, hooks and SSH keep
//! working. Every write operation goes through here.
//!
//! - Files: [`stage`], [`unstage`], [`discard`], [`stage_all`] and, for one
//!   block of a diff, [`apply_hunk`].
//! - Commits: [`commit`].
//! - Branches and tags: [`create_branch`], [`switch_branch`],
//!   [`rename_branch`], [`delete_branch`], [`create_tag`], [`delete_tag`].

use std::io::Write as _;
use std::path::Path;
use std::process::{Command, Stdio};

use crate::{ChangeKind, Error, FileChange};

/// What `git` printed and whether it succeeded.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Output {
    pub success: bool,
    pub stdout: String,
    pub stderr: String,
}

impl Output {
    /// Standard error and standard output together, as a person would have
    /// seen them in a terminal.
    pub fn combined(&self) -> String {
        let (out, err) = (self.stdout.trim(), self.stderr.trim());
        match (out.is_empty(), err.is_empty()) {
            (true, _) => err.to_string(),
            (_, true) => out.to_string(),
            _ => format!("{err}\n{out}"),
        }
    }
}

/// How to start `git`.
#[derive(Default)]
pub(crate) struct Run<'a> {
    pub stdin: Option<&'a [u8]>,
    /// Ask for English messages, so errors can be recognized. Left off when
    /// user hooks run, so they keep the person's locale.
    pub english: bool,
    /// Never open an editor: keep the message git prepared (merge and
    /// rebase).
    pub no_editor: bool,
    /// Sign in to github.com with this account (see [`crate::git_auth`]).
    pub auth: Option<&'a crate::git_auth::GitAuth>,
}

fn command(repo: &Path, args: &[&str], run: &Run<'_>) -> Command {
    let mut cmd = Command::new("git");
    cmd.arg("-C").arg(repo).args(["-c", "core.quotepath=false"]);
    if let Some(auth) = run.auth {
        auth.apply(&mut cmd);
    }
    cmd.args(args)
        .stdin(if run.stdin.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        // Never wait for a password or an editor nobody can see.
        .env("GIT_TERMINAL_PROMPT", "0");
    if run.english {
        cmd.env("LC_ALL", "C").env("LANGUAGE", "C");
    }
    if run.no_editor {
        cmd.env("GIT_EDITOR", "true")
            .env("GIT_SEQUENCE_EDITOR", "true")
            .env("GIT_MERGE_AUTOEDIT", "no");
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        // CREATE_NO_WINDOW: no console window flashing over the app.
        cmd.creation_flags(0x0800_0000);
    }
    cmd
}

pub(crate) fn spawn(repo: &Path, args: &[&str], run: Run<'_>) -> Result<Output, Error> {
    let mut child = command(repo, args, &run)
        .spawn()
        .map_err(|e| Error::Spawn(e.to_string()))?;
    if let Some(input) = run.stdin {
        let mut stdin = child.stdin.take().expect("stdin is piped");
        let input = input.to_vec();
        // Written from another thread so a large input cannot deadlock
        // against a full output pipe.
        let writer = std::thread::spawn(move || {
            let _ = stdin.write_all(&input);
        });
        let output = child
            .wait_with_output()
            .map_err(|e| Error::Spawn(e.to_string()))?;
        let _ = writer.join();
        return Ok(to_output(output));
    }
    let output = child
        .wait_with_output()
        .map_err(|e| Error::Spawn(e.to_string()))?;
    Ok(to_output(output))
}

fn to_output(output: std::process::Output) -> Output {
    Output {
        success: output.status.success(),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    }
}

pub(crate) fn check(output: Output) -> Result<String, Error> {
    if output.success {
        Ok(output.stdout)
    } else {
        Err(Error::Git(output.combined()))
    }
}

/// Runs `git -C <repo> <args>` and returns its standard output.
pub fn run(repo: &Path, args: &[&str]) -> Result<String, Error> {
    check(spawn(repo, args, Run::default())?)
}

/// Like [`run`], with English messages so failures can be explained.
pub(crate) fn run_en(repo: &Path, args: &[&str]) -> Result<String, Error> {
    check(spawn(
        repo,
        args,
        Run {
            english: true,
            ..Run::default()
        },
    )?)
}

/// Runs `git` with English messages, calling `progress` with each line it
/// prints on standard error as it goes (git redraws progress lines with a
/// carriage return; each redraw is reported). The returned output keeps only
/// the final version of each line.
/// Signed in to github.com as `auth` when given (see [`crate::git_auth`]).
pub(crate) fn run_progress_as(
    repo: &Path,
    args: &[&str],
    auth: Option<&crate::git_auth::GitAuth>,
    progress: &(dyn Fn(&str) + Sync),
) -> Result<Output, Error> {
    use std::io::Read as _;
    let run = Run {
        english: true,
        auth,
        ..Run::default()
    };
    let mut child = command(repo, args, &run)
        .spawn()
        .map_err(|e| Error::Spawn(e.to_string()))?;
    let mut stdout = child.stdout.take().expect("stdout is piped");
    let mut stderr = child.stderr.take().expect("stderr is piped");
    let reader = std::thread::spawn(move || {
        let mut out = Vec::new();
        let _ = stdout.read_to_end(&mut out);
        out
    });
    let mut lines: Vec<String> = Vec::new();
    let mut line: Vec<u8> = Vec::new();
    let mut buf = [0u8; 4096];
    loop {
        let n = match stderr.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => n,
        };
        for &b in &buf[..n] {
            match b {
                b'\r' | b'\n' => {
                    // Leading tabs stay: git indents file lists with them.
                    let text = String::from_utf8_lossy(&line).trim_end().to_string();
                    if !text.trim().is_empty() {
                        progress(text.trim());
                        if b == b'\n' {
                            lines.push(text);
                        }
                    }
                    line.clear();
                }
                _ => line.push(b),
            }
        }
    }
    let rest = String::from_utf8_lossy(&line).trim_end().to_string();
    if !rest.trim().is_empty() {
        lines.push(rest);
    }
    let status = child.wait().map_err(|e| Error::Spawn(e.to_string()))?;
    let out = reader.join().unwrap_or_default();
    Ok(Output {
        success: status.success(),
        stdout: String::from_utf8_lossy(&out).into_owned(),
        stderr: lines.join("\n"),
    })
}

/// Like [`run`], returning the raw bytes of standard output (diffs keep
/// their exact line endings).
pub fn run_bytes(repo: &Path, args: &[&str]) -> Result<Vec<u8>, Error> {
    let output = command(
        repo,
        args,
        &Run {
            english: true,
            ..Run::default()
        },
    )
    .output()
    .map_err(|e| Error::Spawn(e.to_string()))?;
    if output.status.success() {
        Ok(output.stdout)
    } else {
        Err(Error::Git(
            String::from_utf8_lossy(&output.stderr).trim().to_string(),
        ))
    }
}

// Files.

/// Paths a change touches: a renamed file also touches its old path.
fn paths_of(files: &[FileChange]) -> Vec<&str> {
    let mut out = Vec::new();
    for f in files {
        out.push(f.path.as_str());
        if let Some(old) = &f.old_path {
            out.push(old.as_str());
        }
    }
    out
}

/// The `git` option (before the subcommand) that takes paths as they are
/// written. Without it `[id].tsx` is a pattern that also matches `i.tsx`:
/// discarding one would throw away the other. Needed wherever a file's path
/// is handed to git.
pub(crate) const LITERAL_PATHS: &str = "--literal-pathspecs";

/// Bytes of paths given to one `git` run at most: Windows refuses command
/// lines over 32,767 characters.
const MAX_PATHS_BYTES: usize = 16_000;

/// Runs `git <args> -- <paths>` with the paths taken as they are written,
/// in as many runs as they need to fit in a command line.
pub(crate) fn run_paths(repo: &Path, args: &[&str], paths: &[&str]) -> Result<(), Error> {
    let mut rest = paths;
    while !rest.is_empty() {
        let mut bytes = 0;
        let fit = rest
            .iter()
            .take_while(|p| {
                bytes += p.len() + 3;
                bytes <= MAX_PATHS_BYTES
            })
            .count()
            .max(1);
        let (now, later) = rest.split_at(fit);
        let mut all = vec![LITERAL_PATHS];
        all.extend_from_slice(args);
        all.push("--");
        all.extend_from_slice(now);
        run_en(repo, &all)?;
        rest = later;
    }
    Ok(())
}

/// Adds the files to the next commit (new and deleted files too).
pub fn stage(repo: &Path, files: &[FileChange]) -> Result<(), Error> {
    run_paths(repo, &["add", "-A"], &paths_of(files))
}

/// Adds every change in the working folder to the next commit.
pub fn stage_all(repo: &Path) -> Result<(), Error> {
    run_en(repo, &["add", "-A"]).map(drop)
}

/// Whether the current branch has at least one commit.
pub(crate) fn has_head(repo: &Path) -> bool {
    run(repo, &["rev-parse", "--verify", "--quiet", "HEAD"]).is_ok()
}

/// Takes the files out of the next commit; their changes stay in the folder.
pub fn unstage(repo: &Path, files: &[FileChange]) -> Result<(), Error> {
    if files.is_empty() {
        return Ok(());
    }
    let paths = paths_of(files);
    if has_head(repo) {
        run_paths(repo, &["reset", "--quiet", "HEAD"], &paths)
    } else {
        // Nothing committed yet: there is no HEAD to reset to.
        run_paths(
            repo,
            &["rm", "--cached", "--quiet", "-r", "--ignore-unmatch"],
            &paths,
        )
    }
}

/// Throws away the changes not yet staged: tracked files go back to their
/// staged (or last committed) content and new files are deleted. This
/// cannot be undone; ask first.
pub fn discard(repo: &Path, files: &[FileChange]) -> Result<(), Error> {
    let (new, tracked): (Vec<FileChange>, Vec<FileChange>) = files
        .iter()
        .cloned()
        .partition(|f| f.kind == ChangeKind::Untracked);
    run_paths(repo, &["checkout", "--quiet"], &paths_of(&tracked))?;
    run_paths(repo, &["clean", "--force", "--quiet"], &paths_of(&new))
}

/// What to do with one block of a diff.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HunkAction {
    /// Add a block of the unstaged diff to the next commit.
    Stage,
    /// Take a block of the staged diff out of the next commit.
    Unstage,
    /// Throw away a block of the unstaged diff. Cannot be undone.
    Discard,
}

/// Applies one block of a diff, given as a patch made by
/// [`crate::patch::FilePatch::hunk_patch`].
pub fn apply_hunk(repo: &Path, patch: &[u8], action: HunkAction) -> Result<(), Error> {
    let mut args = vec!["apply", "--whitespace=nowarn"];
    match action {
        HunkAction::Stage => args.push("--cached"),
        HunkAction::Unstage => args.extend(["--cached", "--reverse"]),
        HunkAction::Discard => args.push("--reverse"),
    }
    args.push("-");
    check(spawn(
        repo,
        &args,
        Run {
            stdin: Some(patch),
            english: true,
            ..Run::default()
        },
    )?)
    .map(drop)
}

// Commits.

/// Makes a commit with what is staged, running the repository's hooks.
/// With `amend`, replaces the last commit instead. Returns git's output.
pub fn commit(repo: &Path, message: &str, amend: bool) -> Result<String, Error> {
    let mut args = vec!["commit", "--file=-"];
    if amend {
        args.push("--amend");
    }
    let output = spawn(
        repo,
        &args,
        Run {
            stdin: Some(message.as_bytes()),
            ..Run::default()
        },
    )?;
    if output.success {
        return Ok(output.combined());
    }
    let text = output.combined();
    if crate::problem::explain(&text) == crate::problem::Problem::Unknown && has_commit_hooks(repo)
    {
        return Err(Error::Hook(text));
    }
    Err(Error::Git(text))
}

/// Whether a hook that can stop a commit is installed.
pub(crate) fn has_commit_hooks(repo: &Path) -> bool {
    let Ok(dir) = run(repo, &["rev-parse", "--git-path", "hooks"]) else {
        return false;
    };
    let dir = repo.join(dir.trim());
    ["pre-commit", "prepare-commit-msg", "commit-msg"]
        .iter()
        .any(|hook| dir.join(hook).is_file())
}

// Branches and tags.

/// Whether `name` can be a branch or tag name (the rules of
/// `git check-ref-format`).
pub fn valid_ref_name(name: &str) -> bool {
    if name.is_empty()
        || name == "@"
        || name.starts_with('-')
        || name.starts_with('/')
        || name.ends_with('/')
        || name.ends_with('.')
        || name.contains("..")
        || name.contains("//")
        || name.contains("@{")
    {
        return false;
    }
    if name
        .chars()
        .any(|c| c.is_control() || matches!(c, ' ' | '~' | '^' | ':' | '?' | '*' | '[' | '\\'))
    {
        return false;
    }
    name.split('/')
        .all(|part| !part.starts_with('.') && !part.ends_with(".lock"))
}

/// Creates a branch at `start` (a commit id, branch or tag; `None` is the
/// current commit) and optionally switches to it. It follows no remote
/// branch, not even one it starts at: a new branch made from `origin/main`
/// must not push to `main`.
pub fn create_branch(
    repo: &Path,
    name: &str,
    start: Option<&str>,
    switch: bool,
) -> Result<(), Error> {
    if !valid_ref_name(name) {
        return Err(Error::Git(format!(
            "fatal: '{name}' is not a valid branch name"
        )));
    }
    let start = start.unwrap_or("HEAD");
    if switch {
        run_en(
            repo,
            &["switch", "--quiet", "--no-track", "-c", name, start],
        )
        .map(drop)
    } else {
        run_en(repo, &["branch", "--no-track", name, start]).map(drop)
    }
}

/// Switches to a branch. A remote branch name such as `feature` (with no
/// local branch yet) gets a local branch that tracks it. Uncommitted changes
/// come along; if they would be lost, git refuses and nothing changes.
pub fn switch_branch(repo: &Path, name: &str) -> Result<(), Error> {
    run_en(repo, &["switch", "--quiet", name]).map(drop)
}

/// Renames a local branch.
pub fn rename_branch(repo: &Path, old: &str, new: &str) -> Result<(), Error> {
    if !valid_ref_name(new) {
        return Err(Error::Git(format!(
            "fatal: '{new}' is not a valid branch name"
        )));
    }
    run_en(repo, &["branch", "--move", old, new]).map(drop)
}

/// Deletes a local branch. Without `force`, git refuses when the branch has
/// commits that no other branch has.
pub fn delete_branch(repo: &Path, name: &str, force: bool) -> Result<(), Error> {
    let flag = if force { "-D" } else { "-d" };
    run_en(repo, &["branch", flag, name]).map(drop)
}

/// Creates a tag on `target`: annotated when there is a message.
pub fn create_tag(
    repo: &Path,
    name: &str,
    target: &str,
    message: Option<&str>,
) -> Result<(), Error> {
    if !valid_ref_name(name) {
        return Err(Error::Git(format!(
            "fatal: '{name}' is not a valid tag name"
        )));
    }
    match message.map(str::trim).filter(|m| !m.is_empty()) {
        Some(message) => check(spawn(
            repo,
            &["tag", "--annotate", "--file=-", name, target],
            Run {
                stdin: Some(message.as_bytes()),
                english: true,
                ..Run::default()
            },
        )?)
        .map(drop),
        None => run_en(repo, &["tag", "--no-sign", name, target]).map(drop),
    }
}

/// Deletes a tag from this repository (not from remotes).
pub fn delete_tag(repo: &Path, name: &str) -> Result<(), Error> {
    run_en(repo, &["tag", "--delete", name]).map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_repo::TempRepo;

    #[test]
    fn ref_names() {
        for good in ["main", "feature/login", "fix-1.2", "a@b", "ñandú"] {
            assert!(valid_ref_name(good), "{good}");
        }
        for bad in [
            "", "-x", "a b", "a..b", "a/", "/a", "a.", ".a", "a/.b", "a.lock", "a~1", "a^", "a:b",
            "a?", "a*", "a[", "a\\b", "@", "a@{1}", "a//b",
        ] {
            assert!(!valid_ref_name(bad), "{bad}");
        }
    }

    #[test]
    fn create_switch_rename_and_delete_branches() {
        let repo = TempRepo::new("branches");
        repo.write("a.txt", "one\n");
        repo.commit("first");
        let first = repo.git(&["rev-parse", "HEAD"]).trim().to_string();
        repo.write("a.txt", "two\n");
        repo.commit("second");

        create_branch(&repo.0, "from-first", Some(&first), false).unwrap();
        assert_eq!(repo.git(&["rev-parse", "from-first"]).trim(), first);
        assert_eq!(repo.current_branch(), "main");

        create_branch(&repo.0, "topic", None, true).unwrap();
        assert_eq!(repo.current_branch(), "topic");
        let err = create_branch(&repo.0, "topic", None, false).unwrap_err();
        assert_eq!(
            crate::problem::explain(&err.to_string()),
            crate::problem::Problem::AlreadyExists
        );

        rename_branch(&repo.0, "topic", "topic-2").unwrap();
        assert_eq!(repo.current_branch(), "topic-2");

        switch_branch(&repo.0, "main").unwrap();
        // `from-first` is behind main: deleting it loses nothing.
        delete_branch(&repo.0, "from-first", false).unwrap();

        // A branch with its own commit is not merged anywhere.
        create_branch(&repo.0, "lonely", None, true).unwrap();
        repo.write("b.txt", "b\n");
        repo.commit("only here");
        switch_branch(&repo.0, "main").unwrap();
        let err = delete_branch(&repo.0, "lonely", false).unwrap_err();
        assert_eq!(
            crate::problem::explain(&err.to_string()),
            crate::problem::Problem::NotMerged
        );
        delete_branch(&repo.0, "lonely", true).unwrap();
        assert!(repo.git(&["branch", "--list", "lonely"]).trim().is_empty());
    }

    #[test]
    fn switch_refuses_to_lose_changes() {
        let repo = TempRepo::new("switch-dirty");
        repo.write("a.txt", "one\n");
        repo.commit("first");
        create_branch(&repo.0, "other", None, true).unwrap();
        repo.write("a.txt", "other\n");
        repo.commit("on other");
        switch_branch(&repo.0, "main").unwrap();
        repo.write("a.txt", "mine, not committed\n");

        let err = switch_branch(&repo.0, "other").unwrap_err();
        assert_eq!(
            crate::problem::explain(&err.to_string()),
            crate::problem::Problem::LocalChanges(vec!["a.txt".into()])
        );
        assert_eq!(repo.current_branch(), "main");
        assert_eq!(repo.read("a.txt"), "mine, not committed\n");
    }

    #[test]
    fn tags_light_and_annotated() {
        let repo = TempRepo::new("tags");
        repo.write("a.txt", "one\n");
        repo.commit("first");
        create_tag(&repo.0, "v1", "HEAD", None).unwrap();
        create_tag(&repo.0, "v2", "HEAD", Some("Release two")).unwrap();
        assert_eq!(repo.git(&["cat-file", "-t", "v1"]).trim(), "commit");
        assert_eq!(repo.git(&["cat-file", "-t", "v2"]).trim(), "tag");
        let err = create_tag(&repo.0, "v1", "HEAD", None).unwrap_err();
        assert_eq!(
            crate::problem::explain(&err.to_string()),
            crate::problem::Problem::AlreadyExists
        );
        delete_tag(&repo.0, "v1").unwrap();
        assert!(repo.git(&["tag", "--list", "v1"]).trim().is_empty());
    }

    #[test]
    fn commit_and_amend() {
        let repo = TempRepo::new("commit");
        repo.write("a.txt", "one\n");
        stage_all(&repo.0).unwrap();
        commit(&repo.0, "First\n\nWith a body.", false).unwrap();
        assert_eq!(repo.git(&["log", "-1", "--format=%s"]).trim(), "First");
        assert_eq!(
            repo.git(&["log", "-1", "--format=%b"]).trim(),
            "With a body."
        );

        commit(&repo.0, "First, reworded", true).unwrap();
        assert_eq!(repo.git(&["rev-list", "--count", "HEAD"]).trim(), "1");
        assert_eq!(
            repo.git(&["log", "-1", "--format=%s"]).trim(),
            "First, reworded"
        );

        // Nothing staged: git refuses and says so.
        let err = commit(&repo.0, "Empty", false).unwrap_err();
        assert_eq!(
            crate::problem::explain(&err.to_string()),
            crate::problem::Problem::NothingToCommit
        );
    }

    #[test]
    fn failing_hook_is_reported_as_hook() {
        let repo = TempRepo::new("hook");
        repo.write("a.txt", "one\n");
        stage_all(&repo.0).unwrap();
        let hooks = repo.0.join(".git").join("hooks");
        std::fs::create_dir_all(&hooks).unwrap();
        let hook = hooks.join("pre-commit");
        std::fs::write(
            &hook,
            "#!/bin/sh\necho 'lint: trailing spaces in a.txt'\nexit 1\n",
        )
        .unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        match commit(&repo.0, "Blocked", false) {
            Err(Error::Hook(text)) => assert!(text.contains("trailing spaces"), "{text}"),
            other => panic!("hook failure expected, got {other:?}"),
        }
    }

    fn change(path: &str, kind: ChangeKind) -> FileChange {
        FileChange {
            path: path.into(),
            old_path: None,
            kind,
        }
    }

    #[test]
    fn paths_are_not_patterns() {
        let repo = TempRepo::new("literal-paths");
        repo.write("[id].tsx", "one\n");
        repo.write("i.tsx", "one\n");
        repo.commit("first");
        repo.write("[id].tsx", "two\n");
        repo.write("i.tsx", "work\n");
        repo.write("[i].new", "new\n");
        repo.write("i.new", "work\n");

        let file = change("[id].tsx", ChangeKind::Modified);
        stage(&repo.0, std::slice::from_ref(&file)).unwrap();
        assert_eq!(repo.staged("i.tsx"), "one\n");
        repo.git(&["add", "i.tsx"]);
        unstage(&repo.0, std::slice::from_ref(&file)).unwrap();
        assert_eq!(repo.staged("i.tsx"), "work\n");
        repo.git(&["reset", "--quiet"]);

        discard(&repo.0, &[file, change("[i].new", ChangeKind::Untracked)]).unwrap();
        assert_eq!(repo.read("[id].tsx"), "one\n");
        assert_eq!(repo.read("i.tsx"), "work\n");
        assert!(!repo.0.join("[i].new").exists());
        assert_eq!(repo.read("i.new"), "work\n");
    }

    #[test]
    fn many_files_fit_in_the_command_line() {
        let repo = TempRepo::new("many-files");
        repo.write("a.txt", "a\n");
        repo.commit("first");
        let folder = "a-rather-long-folder-name-to-fill-the-command-line/".repeat(2);
        let files: Vec<FileChange> = (0..400)
            .map(|i| change(&format!("{folder}{i}.txt"), ChangeKind::Untracked))
            .collect();
        for f in &files {
            repo.write(&f.path, "new\n");
        }
        stage(&repo.0, &files).unwrap();
        unstage(&repo.0, &files).unwrap();
        discard(&repo.0, &files).unwrap();
        assert!(files.iter().all(|f| !repo.0.join(&f.path).exists()));
    }

    #[test]
    fn a_new_branch_does_not_follow_the_remote_one_it_starts_at() {
        let remote = TempRepo::bare("branch-track-remote");
        let repo = TempRepo::clone_of("branch-track", &remote);
        repo.write("a.txt", "a\n");
        repo.commit("first");
        repo.git(&["push", "--quiet", "origin", "HEAD:main"]);
        create_branch(&repo.0, "feature", Some("origin/main"), true).unwrap();
        assert_eq!(repo.current_branch(), "feature");
        assert!(crate::sync::upstream(&repo.0).is_none());
    }
}
