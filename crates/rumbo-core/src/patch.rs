//! Diffs of uncommitted files split into blocks ("hunks"), so each block can
//! be staged, unstaged or discarded on its own.
//!
//! The diff text comes from the installed `git diff`, kept byte for byte:
//! line endings (`\r\n`) and "no newline at end of file" markers survive, so
//! a block handed back to `git apply` matches the file exactly.

use std::path::Path;

use rumbo_diff::{Kind, Line};

use crate::read::MAX_DIFF_BYTES;
use crate::write::run_bytes;
use crate::{ChangeKind, Error, FileChange};

/// Which side of the uncommitted changes a diff shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Area {
    /// Staged: last commit against the index (what the next commit has).
    Staged,
    /// Not staged yet: index against the working folder.
    Unstaged,
}

/// One block of a diff.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hunk {
    /// The `@@ -a,b +c,d @@ context` line, without the line ending.
    pub header: String,
    /// The lines, without their `+`/`-`/` ` marks and line endings.
    pub lines: Vec<Line>,
    /// The block exactly as git printed it, header included.
    raw: Vec<u8>,
}

/// What a file diff holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PatchBody {
    Text(Vec<Hunk>),
    Binary,
    /// Too large to show; holds the size in bytes.
    TooLarge(usize),
}

/// The diff of one uncommitted file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilePatch {
    /// The `diff --git` header lines, exactly as git printed them.
    header: Vec<u8>,
    pub body: PatchBody,
    /// A new file not yet known to git: its blocks cannot be applied with
    /// `git apply`; stage the whole file instead.
    pub untracked: bool,
}

impl FilePatch {
    pub fn hunks(&self) -> &[Hunk] {
        match &self.body {
            PatchBody::Text(h) => h,
            _ => &[],
        }
    }

    /// A patch with the file header and only block `index`, ready for
    /// [`crate::write::apply_hunk`].
    pub fn hunk_patch(&self, index: usize) -> Option<Vec<u8>> {
        if self.untracked {
            return None;
        }
        let hunk = self.hunks().get(index)?;
        let mut out = self.header.clone();
        out.extend_from_slice(&hunk.raw);
        Some(out)
    }

    /// Lines added and removed.
    pub fn stats(&self) -> (usize, usize) {
        let mut added = 0;
        let mut removed = 0;
        for line in self.hunks().iter().flat_map(|h| &h.lines) {
            match line.kind {
                Kind::Added => added += 1,
                Kind::Removed => removed += 1,
                Kind::Same => {}
            }
        }
        (added, removed)
    }
}

/// Reads the staged or unstaged diff of one file.
pub fn file_patch(repo: &Path, file: &FileChange, area: Area) -> Result<FilePatch, Error> {
    if area == Area::Unstaged && file.kind == ChangeKind::Untracked {
        return untracked_patch(repo, &file.path);
    }
    if area == Area::Unstaged
        && let Ok(meta) = std::fs::metadata(repo.join(&file.path))
        && meta.len() as usize > MAX_DIFF_BYTES
    {
        return Ok(FilePatch {
            header: Vec::new(),
            body: PatchBody::TooLarge(meta.len() as usize),
            untracked: false,
        });
    }
    let mut args = vec![
        crate::write::LITERAL_PATHS,
        "diff",
        "--no-color",
        "--no-ext-diff",
        "--no-textconv",
        "--no-relative",
        "--unified=3",
        "--src-prefix=a/",
        "--dst-prefix=b/",
    ];
    if area == Area::Staged {
        args.push("--cached");
        // A staged rename shows as one file with both paths.
        args.push("-M");
    } else {
        args.push("--no-renames");
    }
    args.push("--");
    args.push(&file.path);
    if area == Area::Staged
        && let Some(old) = &file.old_path
    {
        args.push(old);
    }
    let bytes = run_bytes(repo, &args)?;
    if bytes.len() > MAX_DIFF_BYTES * 2 {
        return Ok(FilePatch {
            header: Vec::new(),
            body: PatchBody::TooLarge(bytes.len()),
            untracked: false,
        });
    }
    Ok(parse(&bytes))
}

/// A new file shown as one block of added lines.
fn untracked_patch(repo: &Path, path: &str) -> Result<FilePatch, Error> {
    let full = repo.join(path);
    let size = std::fs::metadata(&full)
        .map_err(|e| Error::Read(e.to_string()))?
        .len() as usize;
    let body = if size > MAX_DIFF_BYTES {
        PatchBody::TooLarge(size)
    } else {
        let data = std::fs::read(&full).map_err(|e| Error::Read(e.to_string()))?;
        if data[..data.len().min(8000)].contains(&0) {
            PatchBody::Binary
        } else if data.is_empty() {
            PatchBody::Text(Vec::new())
        } else {
            let text = String::from_utf8_lossy(&data);
            let lines: Vec<Line> = text
                .split_inclusive('\n')
                .enumerate()
                .map(|(i, l)| Line {
                    kind: Kind::Added,
                    old: None,
                    new: Some(i + 1),
                    text: l.trim_end_matches(['\n', '\r']).to_string(),
                })
                .collect();
            PatchBody::Text(vec![Hunk {
                header: format!("@@ -0,0 +1,{} @@", lines.len()),
                lines,
                raw: Vec::new(),
            }])
        }
    };
    Ok(FilePatch {
        header: Vec::new(),
        body,
        untracked: true,
    })
}

/// Splits `git diff` output for one file into its header and blocks.
pub fn parse(bytes: &[u8]) -> FilePatch {
    let mut header = Vec::new();
    let mut hunks: Vec<Hunk> = Vec::new();
    let mut binary = false;
    let mut old_no = 0usize;
    let mut new_no = 0usize;
    for raw_line in bytes.split_inclusive(|&b| b == b'\n') {
        let text = String::from_utf8_lossy(raw_line);
        let content = text.trim_end_matches(['\n', '\r']);
        if raw_line.starts_with(b"@@") {
            let (old, new) = hunk_starts(content);
            old_no = old;
            new_no = new;
            hunks.push(Hunk {
                header: content.to_string(),
                lines: Vec::new(),
                raw: raw_line.to_vec(),
            });
            continue;
        }
        let Some(hunk) = hunks.last_mut() else {
            if raw_line.starts_with(b"Binary files ") || raw_line.starts_with(b"GIT binary patch") {
                binary = true;
            }
            header.extend_from_slice(raw_line);
            continue;
        };
        hunk.raw.extend_from_slice(raw_line);
        let (kind, rest) = match raw_line.first() {
            Some(b'+') => (Kind::Added, &content[1..]),
            Some(b'-') => (Kind::Removed, &content[1..]),
            Some(b' ') => (Kind::Same, &content[1..]),
            // `\ No newline at end of file`: kept in the raw text only.
            Some(b'\\') => continue,
            // An empty context line (diff.suppressBlankEmpty).
            _ => (Kind::Same, ""),
        };
        let (old, new) = match kind {
            Kind::Added => (None, Some(new_no)),
            Kind::Removed => (Some(old_no), None),
            Kind::Same => (Some(old_no), Some(new_no)),
        };
        if old.is_some() {
            old_no += 1;
        }
        if new.is_some() {
            new_no += 1;
        }
        hunk.lines.push(Line {
            kind,
            old,
            new,
            text: rest.to_string(),
        });
    }
    let body = if binary {
        PatchBody::Binary
    } else {
        PatchBody::Text(hunks)
    };
    FilePatch {
        header,
        body,
        untracked: false,
    }
}

/// First old and new line numbers of a `@@ -a,b +c,d @@` header.
fn hunk_starts(header: &str) -> (usize, usize) {
    let mut parts = header.split_whitespace().skip(1);
    let start = |part: Option<&str>| {
        part.and_then(|p| p[1..].split(',').next()?.parse::<usize>().ok())
            .unwrap_or(1)
    };
    let old = start(parts.next());
    let new = start(parts.next());
    (old, new)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_repo::TempRepo;
    use crate::write::{HunkAction, apply_hunk, discard, stage, unstage};

    fn change(path: &str, kind: ChangeKind) -> FileChange {
        FileChange {
            path: path.into(),
            old_path: None,
            kind,
        }
    }

    fn numbered(n: usize, eol: &str) -> String {
        (1..=n).map(|i| format!("line {i}{eol}")).collect()
    }

    /// A file of 20 lines with changes near the top and the bottom: two
    /// separate blocks.
    fn two_blocks(eol: &str) -> (String, String) {
        let before = numbered(20, eol);
        let after = before
            .replace(&format!("line 2{eol}"), &format!("line 2 changed{eol}"))
            .replace(&format!("line 19{eol}"), &format!("line 19 changed{eol}"));
        (before, after)
    }

    #[test]
    fn parse_counts_lines() {
        let text = b"diff --git a/a b/a\nindex 1..2 100644\n--- a/a\n+++ b/a\n@@ -1,3 +1,3 @@ fn x\n one\n-two\n+TWO\n three\n\\ No newline at end of file\n";
        let patch = parse(text);
        assert_eq!(patch.hunks().len(), 1);
        let hunk = &patch.hunks()[0];
        assert_eq!(hunk.header, "@@ -1,3 +1,3 @@ fn x");
        assert_eq!(hunk.lines.len(), 4);
        assert_eq!(hunk.lines[1].old, Some(2));
        assert_eq!(hunk.lines[2].new, Some(2));
        assert_eq!(patch.stats(), (1, 1));
        let rebuilt = patch.hunk_patch(0).unwrap();
        assert_eq!(rebuilt, text.to_vec());
    }

    #[test]
    fn stage_and_unstage_one_hunk() {
        let repo = TempRepo::new("hunk");
        let (before, after) = two_blocks("\n");
        repo.write("a.txt", &before);
        repo.commit("first");
        repo.write("a.txt", &after);

        let file = change("a.txt", ChangeKind::Modified);
        let patch = file_patch(&repo.0, &file, Area::Unstaged).unwrap();
        assert_eq!(patch.hunks().len(), 2);

        // Stage only the second block.
        apply_hunk(&repo.0, &patch.hunk_patch(1).unwrap(), HunkAction::Stage).unwrap();
        let staged = repo.staged("a.txt");
        assert!(staged.contains("line 19 changed"));
        assert!(!staged.contains("line 2 changed"));
        assert_eq!(repo.read("a.txt"), after, "the folder is untouched");

        let staged_patch = file_patch(&repo.0, &file, Area::Staged).unwrap();
        assert_eq!(staged_patch.hunks().len(), 1);
        let left = file_patch(&repo.0, &file, Area::Unstaged).unwrap();
        assert_eq!(left.hunks().len(), 1);

        // And take it back out.
        apply_hunk(
            &repo.0,
            &staged_patch.hunk_patch(0).unwrap(),
            HunkAction::Unstage,
        )
        .unwrap();
        assert_eq!(repo.staged("a.txt"), before);
        assert_eq!(repo.read("a.txt"), after);
    }

    #[test]
    fn discard_one_hunk() {
        let repo = TempRepo::new("discard-hunk");
        let (before, after) = two_blocks("\n");
        repo.write("a.txt", &before);
        repo.commit("first");
        repo.write("a.txt", &after);
        let file = change("a.txt", ChangeKind::Modified);
        let patch = file_patch(&repo.0, &file, Area::Unstaged).unwrap();
        apply_hunk(&repo.0, &patch.hunk_patch(0).unwrap(), HunkAction::Discard).unwrap();
        let now = repo.read("a.txt");
        assert!(!now.contains("line 2 changed"));
        assert!(now.contains("line 19 changed"));
    }

    #[test]
    fn crlf_file_keeps_its_line_endings() {
        let repo = TempRepo::new("crlf");
        let (before, after) = two_blocks("\r\n");
        repo.write("w.txt", &before);
        repo.commit("first");
        repo.write("w.txt", &after);
        let file = change("w.txt", ChangeKind::Modified);
        let patch = file_patch(&repo.0, &file, Area::Unstaged).unwrap();
        assert_eq!(patch.hunks().len(), 2);
        assert!(
            patch.hunks()[0]
                .lines
                .iter()
                .all(|l| !l.text.ends_with('\r')),
            "shown without the carriage return"
        );
        apply_hunk(&repo.0, &patch.hunk_patch(0).unwrap(), HunkAction::Stage).unwrap();
        let staged = repo.staged("w.txt");
        assert!(staged.contains("line 2 changed\r\n"));
        assert!(staged.contains("line 19\r\n"));
        assert!(!staged.contains("line 19 changed"));
        assert_eq!(staged.matches("\r\n").count(), 20);
    }

    #[test]
    fn autocrlf_folder_with_lf_history() {
        // Windows style: LF in the repository, CRLF in the folder.
        let repo = TempRepo::new("autocrlf");
        repo.git(&["config", "core.autocrlf", "true"]);
        let (before, after) = two_blocks("\r\n");
        repo.write("w.txt", &before);
        repo.commit("first");
        assert!(!repo.staged("w.txt").contains('\r'));
        repo.write("w.txt", &after);
        let file = change("w.txt", ChangeKind::Modified);
        let patch = file_patch(&repo.0, &file, Area::Unstaged).unwrap();
        assert_eq!(patch.hunks().len(), 2);
        apply_hunk(&repo.0, &patch.hunk_patch(1).unwrap(), HunkAction::Stage).unwrap();
        let staged = repo.staged("w.txt");
        assert!(staged.contains("line 19 changed\n"));
        assert!(!staged.contains("line 2 changed"));
        assert!(!staged.contains('\r'));
        // Discarding the other block keeps the folder's CRLF endings.
        apply_hunk(&repo.0, &patch.hunk_patch(0).unwrap(), HunkAction::Discard).unwrap();
        let now = repo.read("w.txt");
        assert!(!now.contains("line 2 changed"));
        assert_eq!(now.matches("\r\n").count(), 20);
    }

    #[test]
    fn missing_final_newline_survives() {
        let repo = TempRepo::new("no-eol");
        repo.write("n.txt", &format!("{}last", numbered(12, "\n")));
        repo.commit("first");
        repo.write(
            "n.txt",
            &format!(
                "{}last changed",
                numbered(12, "\n").replace("line 1\n", "line one\n")
            ),
        );
        let file = change("n.txt", ChangeKind::Modified);
        let patch = file_patch(&repo.0, &file, Area::Unstaged).unwrap();
        assert_eq!(patch.hunks().len(), 2);
        apply_hunk(&repo.0, &patch.hunk_patch(1).unwrap(), HunkAction::Stage).unwrap();
        let staged = repo.staged("n.txt");
        assert!(staged.ends_with("last changed"), "{staged:?}");
        assert!(staged.starts_with("line 1\n"));
    }

    #[test]
    fn untracked_file_is_one_block_and_stages_whole() {
        let repo = TempRepo::new("untracked");
        repo.write("a.txt", "a\n");
        repo.commit("first");
        repo.write("new.txt", "one\ntwo\n");
        let file = change("new.txt", ChangeKind::Untracked);
        let patch = file_patch(&repo.0, &file, Area::Unstaged).unwrap();
        assert!(patch.untracked);
        assert_eq!(patch.hunks().len(), 1);
        assert_eq!(patch.stats(), (2, 0));
        assert_eq!(patch.hunk_patch(0), None);

        stage(&repo.0, std::slice::from_ref(&file)).unwrap();
        assert_eq!(repo.staged("new.txt"), "one\ntwo\n");
        let staged =
            file_patch(&repo.0, &change("new.txt", ChangeKind::Added), Area::Staged).unwrap();
        assert_eq!(staged.stats(), (2, 0));

        unstage(&repo.0, &[change("new.txt", ChangeKind::Added)]).unwrap();
        assert!(repo.git(&["ls-files", "new.txt"]).trim().is_empty());

        discard(&repo.0, std::slice::from_ref(&file)).unwrap();
        assert!(!repo.0.join("new.txt").exists());
    }

    #[test]
    fn unstage_works_before_the_first_commit() {
        let repo = TempRepo::new("unborn");
        repo.write("a.txt", "a\n");
        let file = change("a.txt", ChangeKind::Untracked);
        stage(&repo.0, std::slice::from_ref(&file)).unwrap();
        assert_eq!(repo.staged("a.txt"), "a\n");
        unstage(&repo.0, &[change("a.txt", ChangeKind::Added)]).unwrap();
        assert!(repo.git(&["ls-files"]).trim().is_empty());
    }

    #[test]
    fn discard_whole_file_restores_staged_content() {
        let repo = TempRepo::new("discard-file");
        repo.write("a.txt", "one\n");
        repo.commit("first");
        repo.write("a.txt", "two\n");
        stage(&repo.0, &[change("a.txt", ChangeKind::Modified)]).unwrap();
        repo.write("a.txt", "three\n");
        discard(&repo.0, &[change("a.txt", ChangeKind::Modified)]).unwrap();
        assert_eq!(repo.read("a.txt"), "two\n");
    }

    #[test]
    fn binary_file_is_not_split() {
        let repo = TempRepo::new("binary");
        std::fs::write(repo.0.join("b.bin"), [0u8, 1, 2, 3]).unwrap();
        repo.commit("first");
        std::fs::write(repo.0.join("b.bin"), [0u8, 9, 9, 9]).unwrap();
        let patch = file_patch(
            &repo.0,
            &change("b.bin", ChangeKind::Modified),
            Area::Unstaged,
        )
        .unwrap();
        assert_eq!(patch.body, PatchBody::Binary);
    }
}
