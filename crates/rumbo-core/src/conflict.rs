//! Conflict markers in a file: finding each conflicted block and writing the
//! file back with some blocks resolved.
//!
//! Git writes a block like this (the `|||||||` part only with
//! `merge.conflictStyle = diff3` or `zdiff3`):
//!
//! ```text
//! <<<<<<< HEAD
//! our lines
//! ||||||| base
//! the lines before both changes
//! =======
//! their lines
//! >>>>>>> topic
//! ```
//!
//! Line endings are kept as they are, so a file with CRLF stays CRLF.

/// One conflicted block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    /// Lines of the checked-out side, each with its line ending.
    pub ours: String,
    /// The common ancestor's lines (diff3 style only).
    pub base: Option<String>,
    pub theirs: String,
    /// Text after `<<<<<<<` (usually `HEAD`).
    pub ours_label: String,
    /// Text after `>>>>>>>` (usually the other branch or commit).
    pub theirs_label: String,
    /// The block exactly as it is in the file, markers included.
    raw: String,
    /// The chosen text, once resolved.
    pub resolution: Option<String>,
}

/// A part of a file: plain text or a conflicted block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Part {
    Text(String),
    Conflict(Block),
}

/// How to resolve a block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Choice {
    Ours,
    Theirs,
    /// Ours, then theirs.
    Both,
    /// Theirs, then ours.
    BothTheirsFirst,
    /// Text written by hand.
    Text(String),
}

/// A file split into text and conflicted blocks.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ConflictFile {
    pub parts: Vec<Part>,
}

const SIZE: usize = 7;

/// Whether `line` is a marker made of `c` (exactly seven of them, then the
/// end of the line or a space and a label). Returns the label.
fn marker(line: &str, c: char) -> Option<String> {
    let body = line.trim_end_matches(['\n', '\r']);
    let count = body.chars().take_while(|&x| x == c).count();
    if count != SIZE {
        return None;
    }
    let rest = &body[SIZE..];
    if rest.is_empty() {
        Some(String::new())
    } else {
        rest.strip_prefix(' ').map(|label| label.trim().to_string())
    }
}

/// Whether the text has at least one complete conflicted block.
pub fn has_markers(text: &str) -> bool {
    ConflictFile::parse(text).blocks() > 0
}

/// Adds a line ending to `text` if it has none, copying the style of
/// `like`.
fn ensure_newline(text: &mut String, like: &str) {
    if !text.is_empty() && !text.ends_with('\n') {
        text.push_str(if like.contains("\r\n") { "\r\n" } else { "\n" });
    }
}

impl ConflictFile {
    pub fn parse(text: &str) -> Self {
        enum State {
            Text,
            Ours,
            Base,
            Theirs,
        }
        let mut parts = Vec::new();
        let mut text_buf = String::new();
        let mut state = State::Text;
        let mut block = Block {
            ours: String::new(),
            base: None,
            theirs: String::new(),
            ours_label: String::new(),
            theirs_label: String::new(),
            raw: String::new(),
            resolution: None,
        };
        for line in text.split_inclusive('\n') {
            match state {
                State::Text => {
                    if let Some(label) = marker(line, '<') {
                        block = Block {
                            ours: String::new(),
                            base: None,
                            theirs: String::new(),
                            ours_label: label,
                            theirs_label: String::new(),
                            raw: line.to_string(),
                            resolution: None,
                        };
                        state = State::Ours;
                    } else {
                        text_buf.push_str(line);
                    }
                }
                State::Ours | State::Base => {
                    block.raw.push_str(line);
                    if marker(line, '|').is_some() && matches!(state, State::Ours) {
                        block.base = Some(String::new());
                        state = State::Base;
                    } else if marker(line, '=').is_some_and(|l| l.is_empty()) {
                        state = State::Theirs;
                    } else if matches!(state, State::Ours) {
                        block.ours.push_str(line);
                    } else if let Some(base) = &mut block.base {
                        base.push_str(line);
                    }
                }
                State::Theirs => {
                    block.raw.push_str(line);
                    if let Some(label) = marker(line, '>') {
                        block.theirs_label = label;
                        if !text_buf.is_empty() {
                            parts.push(Part::Text(std::mem::take(&mut text_buf)));
                        }
                        parts.push(Part::Conflict(block.clone()));
                        state = State::Text;
                    } else {
                        block.theirs.push_str(line);
                    }
                }
            }
        }
        // An unfinished block is not a conflict: keep it as text.
        if !matches!(state, State::Text) {
            text_buf.push_str(&block.raw);
        }
        if !text_buf.is_empty() {
            parts.push(Part::Text(text_buf));
        }
        Self { parts }
    }

    /// The conflicted blocks, in order.
    pub fn block_list(&self) -> impl Iterator<Item = &Block> {
        self.parts.iter().filter_map(|p| match p {
            Part::Conflict(b) => Some(b),
            Part::Text(_) => None,
        })
    }

    /// How many conflicted blocks there are.
    pub fn blocks(&self) -> usize {
        self.block_list().count()
    }

    /// How many blocks are not resolved yet.
    pub fn pending(&self) -> usize {
        self.block_list().filter(|b| b.resolution.is_none()).count()
    }

    fn block_mut(&mut self, index: usize) -> Option<&mut Block> {
        self.parts
            .iter_mut()
            .filter_map(|p| match p {
                Part::Conflict(b) => Some(b),
                Part::Text(_) => None,
            })
            .nth(index)
    }

    /// Resolves block `index` (counting conflicted blocks only).
    pub fn resolve(&mut self, index: usize, choice: Choice) {
        let Some(block) = self.block_mut(index) else {
            return;
        };
        let text = match choice {
            Choice::Ours => block.ours.clone(),
            Choice::Theirs => block.theirs.clone(),
            Choice::Both => {
                let mut t = block.ours.clone();
                ensure_newline(&mut t, &block.raw);
                t.push_str(&block.theirs);
                t
            }
            Choice::BothTheirsFirst => {
                let mut t = block.theirs.clone();
                ensure_newline(&mut t, &block.raw);
                t.push_str(&block.ours);
                t
            }
            Choice::Text(mut t) => {
                // The next line must not end up glued to the last one.
                ensure_newline(&mut t, &block.raw);
                t
            }
        };
        block.resolution = Some(text);
    }

    /// Undoes the resolution of block `index`.
    pub fn unresolve(&mut self, index: usize) {
        if let Some(block) = self.block_mut(index) {
            block.resolution = None;
        }
    }

    /// The file's text: resolved blocks replaced by their resolution, the
    /// rest exactly as they were (markers included).
    pub fn render(&self) -> String {
        let mut out = String::new();
        for part in &self.parts {
            match part {
                Part::Text(t) => out.push_str(t),
                Part::Conflict(b) => out.push_str(b.resolution.as_deref().unwrap_or(&b.raw)),
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NORMAL: &str = "top\n<<<<<<< HEAD\nmine 1\nmine 2\n=======\ntheirs\n>>>>>>> topic\nmiddle\n<<<<<<< HEAD\na\n=======\nb\n>>>>>>> topic\nend\n";

    #[test]
    fn parses_normal_markers() {
        let file = ConflictFile::parse(NORMAL);
        assert_eq!(file.blocks(), 2);
        assert_eq!(file.pending(), 2);
        let first = file.block_list().next().unwrap();
        assert_eq!(first.ours, "mine 1\nmine 2\n");
        assert_eq!(first.theirs, "theirs\n");
        assert_eq!(first.base, None);
        assert_eq!(first.ours_label, "HEAD");
        assert_eq!(first.theirs_label, "topic");
        // Nothing resolved: the file is unchanged.
        assert_eq!(file.render(), NORMAL);
        assert!(has_markers(NORMAL));
    }

    #[test]
    fn resolves_each_way() {
        let mut file = ConflictFile::parse(NORMAL);
        file.resolve(0, Choice::Ours);
        assert_eq!(file.pending(), 1);
        file.resolve(1, Choice::Both);
        assert_eq!(file.pending(), 0);
        assert_eq!(file.render(), "top\nmine 1\nmine 2\nmiddle\na\nb\nend\n");
        assert!(!has_markers(&file.render()));

        file.resolve(0, Choice::Theirs);
        file.resolve(1, Choice::BothTheirsFirst);
        assert_eq!(file.render(), "top\ntheirs\nmiddle\nb\na\nend\n");

        file.resolve(0, Choice::Text("by hand".into()));
        file.unresolve(1);
        assert_eq!(file.pending(), 1);
        let text = file.render();
        assert!(text.starts_with("top\nby hand\nmiddle\n<<<<<<< HEAD\n"));
    }

    #[test]
    fn parses_diff3_markers() {
        let text = "<<<<<<< ours\nmine\n||||||| merged common ancestors\nbase line\n=======\ntheirs\n>>>>>>> theirs\n";
        let file = ConflictFile::parse(text);
        let block = file.block_list().next().unwrap();
        assert_eq!(block.ours, "mine\n");
        assert_eq!(block.base.as_deref(), Some("base line\n"));
        assert_eq!(block.theirs, "theirs\n");
        assert_eq!(block.theirs_label, "theirs");
        assert_eq!(file.render(), text);
    }

    #[test]
    fn keeps_crlf_and_handles_empty_sides() {
        let text = "a\r\n<<<<<<< HEAD\r\n=======\r\nnew\r\n>>>>>>> x\r\nb";
        let mut file = ConflictFile::parse(text);
        let block = file.block_list().next().unwrap();
        assert_eq!(block.ours, "");
        assert_eq!(block.theirs, "new\r\n");
        file.resolve(0, Choice::Both);
        assert_eq!(file.render(), "a\r\nnew\r\nb");
        file.resolve(0, Choice::Text("typed".into()));
        assert_eq!(file.render(), "a\r\ntyped\r\nb");
    }

    #[test]
    fn ignores_things_that_only_look_like_markers() {
        // Eight characters, a marker inside text, an unfinished block.
        let text = "<<<<<<<< not\n======= x\nfoo <<<<<<< bar\n<<<<<<< HEAD\nunfinished\n";
        let file = ConflictFile::parse(text);
        assert_eq!(file.blocks(), 0);
        assert_eq!(file.render(), text);
        assert!(!has_markers(text));
    }
}
