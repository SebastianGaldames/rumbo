//! Editing an uncommitted file in place: reading it as text, putting edited
//! text back with the file's own line endings, and replacing one block of
//! lines.
//!
//! Only UTF-8 text is edited. Binary files, other encodings and very large
//! files are refused, so nothing is ever written in a form the file did not
//! have. The line ending (`\n` or `\r\n`), a UTF-8 byte order mark and a
//! missing newline at the end of the file are kept.

use std::fmt;
use std::path::Path;

use crate::patch::Area;
use crate::read::MAX_DIFF_BYTES;
use crate::write::run_bytes;

/// Why a file cannot be edited.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditError {
    /// The file has bytes that are not text.
    Binary,
    /// The file is text, but not UTF-8.
    NotUtf8,
    /// Too large to edit here; holds the size in bytes.
    TooLarge(usize),
    /// The file is not in the working folder (deleted).
    Missing,
    /// The file changed on disk since the block was read.
    Changed,
    /// Reading or writing failed; holds the reason.
    Io(String),
}

impl fmt::Display for EditError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EditError::Binary => f.write_str("binary file"),
            EditError::NotUtf8 => f.write_str("not UTF-8 text"),
            EditError::TooLarge(n) => write!(f, "file too large ({n} bytes)"),
            EditError::Missing => f.write_str("file not found"),
            EditError::Changed => f.write_str("the file changed on disk"),
            EditError::Io(e) => f.write_str(e),
        }
    }
}

impl std::error::Error for EditError {}

const BOM: &[u8] = b"\xEF\xBB\xBF";

/// A text file ready to edit: its text with `\n` line endings, and how to
/// write it back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextFile {
    /// The text, lines ending in `\n` only.
    pub text: String,
    /// The file uses `\r\n` (most of its lines do).
    pub crlf: bool,
    /// The file starts with a UTF-8 byte order mark.
    pub bom: bool,
}

impl TextFile {
    /// The bytes to write for `text` (with `\n` endings), in this file's
    /// format.
    pub fn encode(&self, text: &str) -> Vec<u8> {
        let mut out = Vec::with_capacity(text.len() + 16);
        if self.bom {
            out.extend_from_slice(BOM);
        }
        if self.crlf {
            // Normalize first, so a `\r\n` that slipped in is not doubled.
            let text = text.replace("\r\n", "\n");
            out.extend_from_slice(text.replace('\n', "\r\n").as_bytes());
        } else {
            out.extend_from_slice(text.as_bytes());
        }
        out
    }
}

/// Reads file bytes as editable text.
pub fn decode(bytes: &[u8]) -> Result<TextFile, EditError> {
    if bytes.len() > MAX_DIFF_BYTES {
        return Err(EditError::TooLarge(bytes.len()));
    }
    if bytes[..bytes.len().min(8000)].contains(&0) {
        return Err(EditError::Binary);
    }
    let (bom, body) = match bytes.strip_prefix(BOM) {
        Some(rest) => (true, rest),
        None => (false, bytes),
    };
    let text = std::str::from_utf8(body).map_err(|_| EditError::NotUtf8)?;
    let crlf_count = text.matches("\r\n").count();
    let lf_count = text.matches('\n').count();
    let crlf = crlf_count > 0 && crlf_count * 2 >= lf_count;
    let text = if crlf {
        text.replace("\r\n", "\n")
    } else {
        text.to_string()
    };
    Ok(TextFile { text, crlf, bom })
}

/// Reads a file of the working folder (`path` relative to `repo`).
pub fn read_file(repo: &Path, path: &str) -> Result<TextFile, EditError> {
    let full = repo.join(path);
    let meta = std::fs::metadata(&full).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => EditError::Missing,
        _ => EditError::Io(e.to_string()),
    })?;
    if meta.len() as usize > MAX_DIFF_BYTES {
        return Err(EditError::TooLarge(meta.len() as usize));
    }
    let bytes = std::fs::read(&full).map_err(|e| EditError::Io(e.to_string()))?;
    decode(&bytes)
}

/// Writes `text` (with `\n` endings) to a file of the working folder, in
/// the format of `like` (line endings, byte order mark).
pub fn write_file(repo: &Path, path: &str, like: &TextFile, text: &str) -> Result<(), EditError> {
    std::fs::write(repo.join(path), like.encode(text)).map_err(|e| EditError::Io(e.to_string()))
}

/// Writes `text` like [`write_file`], unless the file on disk is no longer
/// `saved` (what the editor read or wrote last): someone else changed it
/// meanwhile, and writing would throw that away.
pub fn save_file(
    repo: &Path,
    path: &str,
    like: &TextFile,
    saved: &str,
    text: &str,
) -> Result<(), EditError> {
    match read_file(repo, path) {
        Ok(now) if now.text == saved => {}
        Err(EditError::Missing) => {}
        Err(EditError::Io(e)) => return Err(EditError::Io(e)),
        _ => return Err(EditError::Changed),
    }
    write_file(repo, path, like, text)
}

/// Replaces lines `start..start + old.len()` (0-based) of `text` with
/// `new`. Fails with [`EditError::Changed`] if those lines are no longer
/// `old`. A final newline (or its absence) is kept.
pub fn replace_lines(
    text: &str,
    start: usize,
    old: &[String],
    new: &str,
) -> Result<String, EditError> {
    let mut lines: Vec<&str> = text.split('\n').collect();
    // `split` leaves an empty last piece after a final newline: it is not a
    // line of its own.
    let ends_with_newline = text.ends_with('\n');
    if ends_with_newline {
        lines.pop();
    }
    let end = start + old.len();
    if end > lines.len() || lines[start..end].iter().zip(old).any(|(a, b)| a != b) {
        return Err(EditError::Changed);
    }
    // An empty block removes the lines.
    let new = new.strip_suffix('\n').unwrap_or(new);
    let replacement: Vec<&str> = if new.is_empty() {
        Vec::new()
    } else {
        new.split('\n').collect()
    };
    lines.splice(start..end, replacement);
    let mut out = lines.join("\n");
    if ends_with_newline && !lines.is_empty() {
        out.push('\n');
    }
    Ok(out)
}

/// Replaces one block of a working file: reads it, checks the block is
/// still there, writes it back in the file's own format.
pub fn save_block(
    repo: &Path,
    path: &str,
    start: usize,
    old: &[String],
    new: &str,
) -> Result<(), EditError> {
    let file = read_file(repo, path)?;
    let text = replace_lines(&file.text, start, old, new)?;
    write_file(repo, path, &file, &text)
}

/// The text a working file is compared with: for changes not staged, the
/// staged version (or nothing for a new file); for staged changes, the last
/// commit's version. Returns `(base, new)` file bytes.
pub fn sides(repo: &Path, path: &str, area: Area, untracked: bool) -> (Vec<u8>, Vec<u8>) {
    let show = |spec: String| run_bytes(repo, &["show", &spec]).unwrap_or_default();
    match area {
        Area::Unstaged => {
            let base = if untracked {
                Vec::new()
            } else {
                show(format!(":{path}"))
            };
            (base, std::fs::read(repo.join(path)).unwrap_or_default())
        }
        Area::Staged => (show(format!("HEAD:{path}")), show(format!(":{path}"))),
    }
}

/// A file extension's language name for syntax highlighting (`"text"` when
/// unknown).
pub fn language_of(path: &str) -> &'static str {
    let name = path.rsplit('/').next().unwrap_or(path).to_lowercase();
    if name == "dockerfile" {
        return "bash";
    }
    let ext = name.rsplit_once('.').map(|(_, e)| e).unwrap_or("");
    match ext {
        "rs" => "rust",
        "js" | "mjs" | "cjs" | "jsx" => "javascript",
        "ts" | "mts" | "cts" => "typescript",
        "tsx" => "tsx",
        "py" | "pyi" => "python",
        "go" => "go",
        "c" | "h" => "c",
        "cc" | "cpp" | "cxx" | "hpp" | "hh" | "hxx" => "cpp",
        "cs" => "csharp",
        "java" => "java",
        "kt" | "kts" => "kotlin",
        "swift" => "swift",
        "rb" => "ruby",
        "php" => "php",
        "html" | "htm" | "vue" => "html",
        "css" | "scss" => "css",
        "sh" | "bash" | "zsh" => "bash",
        "toml" => "toml",
        "yaml" | "yml" => "yaml",
        "json" | "jsonc" => "json",
        "md" | "markdown" => "markdown",
        "sql" => "sql",
        _ => "text",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn crlf_round_trip() {
        let bytes = b"one\r\ntwo\r\nthree\r\n";
        let file = decode(bytes).unwrap();
        assert!(file.crlf);
        assert_eq!(file.text, "one\ntwo\nthree\n");
        assert_eq!(file.encode(&file.text), bytes);
        assert_eq!(file.encode("one\nTWO\nthree\n"), b"one\r\nTWO\r\nthree\r\n");
    }

    #[test]
    fn lf_stays_lf() {
        let file = decode(b"a\nb\n").unwrap();
        assert!(!file.crlf);
        assert_eq!(file.encode("a\nb\nc\n"), b"a\nb\nc\n");
    }

    #[test]
    fn missing_final_newline_is_kept() {
        let file = decode(b"a\r\nb").unwrap();
        assert!(file.crlf);
        assert_eq!(file.text, "a\nb");
        assert_eq!(file.encode(&file.text), b"a\r\nb");
        let edited = replace_lines(&file.text, 1, &lines(&["b"]), "B").unwrap();
        assert_eq!(edited, "a\nB");
        let with = replace_lines("a\nb\n", 1, &lines(&["b"]), "B").unwrap();
        assert_eq!(with, "a\nB\n");
    }

    #[test]
    fn bom_is_kept() {
        let file = decode(b"\xEF\xBB\xBFhola\n").unwrap();
        assert!(file.bom);
        assert_eq!(file.text, "hola\n");
        assert_eq!(file.encode("chao\n"), b"\xEF\xBB\xBFchao\n");
    }

    #[test]
    fn refuses_binary_and_other_encodings() {
        assert_eq!(decode(b"a\0b"), Err(EditError::Binary));
        // Latin-1 "ñ".
        assert_eq!(decode(b"a\xF1o\n"), Err(EditError::NotUtf8));
    }

    #[test]
    fn replaces_a_block_and_checks_it_is_still_there() {
        let text = "1\n2\n3\n4\n";
        assert_eq!(
            replace_lines(text, 1, &lines(&["2", "3"]), "dos\ntres\nmás").unwrap(),
            "1\ndos\ntres\nmás\n4\n"
        );
        // Removing lines.
        assert_eq!(
            replace_lines(text, 1, &lines(&["2", "3"]), "").unwrap(),
            "1\n4\n"
        );
        assert_eq!(
            replace_lines(text, 1, &lines(&["x"]), "y"),
            Err(EditError::Changed)
        );
        assert_eq!(
            replace_lines(text, 3, &lines(&["4", "5"]), "y"),
            Err(EditError::Changed)
        );
    }

    #[test]
    fn saves_a_block_in_the_file_format() {
        let dir = std::env::temp_dir().join(format!("rumbo-edit-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("f.txt"), b"a\r\nb\r\nc").unwrap();
        save_block(&dir, "f.txt", 1, &lines(&["b"]), "B\nB2").unwrap();
        assert_eq!(
            std::fs::read(dir.join("f.txt")).unwrap(),
            b"a\r\nB\r\nB2\r\nc"
        );
        assert_eq!(
            save_block(&dir, "f.txt", 1, &lines(&["b"]), "x"),
            Err(EditError::Changed)
        );
        assert_eq!(read_file(&dir, "nope.txt"), Err(EditError::Missing));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn languages() {
        assert_eq!(language_of("src/main.rs"), "rust");
        assert_eq!(language_of("web/App.TSX"), "tsx");
        assert_eq!(language_of("Dockerfile"), "bash");
        assert_eq!(language_of("notes"), "text");
    }

    #[test]
    fn saving_does_not_overwrite_what_others_wrote() {
        let repo = crate::test_repo::TempRepo::new("edit-changed");
        repo.write("a.txt", "one\r\n");
        let file = read_file(&repo.0, "a.txt").unwrap();
        save_file(&repo.0, "a.txt", &file, "one\n", "two\n").unwrap();
        assert_eq!(repo.read("a.txt"), "two\r\n");
        repo.write("a.txt", "someone else\r\n");
        assert_eq!(
            save_file(&repo.0, "a.txt", &file, "two\n", "three\n"),
            Err(EditError::Changed)
        );
        assert_eq!(repo.read("a.txt"), "someone else\r\n");
    }
}
