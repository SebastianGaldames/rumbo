//! Rumbo's own colors on top of the toolkit theme.

use gpui_kit::{Hsla, hsla};
use rumbo_core::ChangeKind;
use rumbo_graph::Slot;

/// Branch colors (hues), chosen to stay apart from the base blue and from
/// each other.
const HUES: [f32; rumbo_graph::PALETTE_LEN] = [28.0, 150.0, 280.0, 186.0, 335.0, 48.0, 95.0, 4.0];

/// Color of a graph line or branch: deeper on light backgrounds, brighter on
/// dark ones.
pub fn slot_color(slot: Slot, dark: bool) -> Hsla {
    let (s, l) = if dark { (0.72, 0.62) } else { (0.70, 0.44) };
    match slot {
        Slot::Base => base_blue(dark),
        Slot::Unknown => hsla(220.0 / 360.0, 0.08, if dark { 0.52 } else { 0.62 }, 1.0),
        Slot::Branch(i) => hsla(HUES[i % HUES.len()] / 360.0, s, l, 1.0),
    }
}

/// The blue of the base branch, also Rumbo's accent.
pub fn base_blue(dark: bool) -> Hsla {
    hsla(
        214.0 / 360.0,
        if dark { 0.90 } else { 0.80 },
        if dark { 0.65 } else { 0.50 },
        1.0,
    )
}

/// Color for a kind of file change.
pub fn change_color(kind: ChangeKind, dark: bool) -> Hsla {
    let l = if dark { 0.62 } else { 0.42 };
    match kind {
        ChangeKind::Added | ChangeKind::Untracked => hsla(145.0 / 360.0, 0.55, l, 1.0),
        ChangeKind::Modified => hsla(38.0 / 360.0, 0.80, l, 1.0),
        ChangeKind::Deleted => hsla(2.0 / 360.0, 0.70, l, 1.0),
        ChangeKind::Renamed => hsla(205.0 / 360.0, 0.65, l, 1.0),
        ChangeKind::Conflicted => hsla(320.0 / 360.0, 0.65, l, 1.0),
    }
}

/// One letter for a kind of file change.
pub fn change_letter(kind: ChangeKind) -> &'static str {
    match kind {
        ChangeKind::Added => "A",
        ChangeKind::Untracked => "N",
        ChangeKind::Modified => "M",
        ChangeKind::Deleted => "D",
        ChangeKind::Renamed => "R",
        ChangeKind::Conflicted => "C",
    }
}

/// Message id for a kind of file change.
pub fn change_label(kind: ChangeKind) -> &'static str {
    match kind {
        ChangeKind::Added => "change-added",
        ChangeKind::Untracked => "change-untracked",
        ChangeKind::Modified => "change-modified",
        ChangeKind::Deleted => "change-deleted",
        ChangeKind::Renamed => "change-renamed",
        ChangeKind::Conflicted => "change-conflicted",
    }
}

/// Background of an added or removed diff line, and of the changed words.
pub fn diff_bg(added: bool, dark: bool, strong: bool) -> Hsla {
    let hue = if added { 140.0 } else { 0.0 };
    let alpha = match (strong, dark) {
        (false, false) => 0.10,
        (false, true) => 0.14,
        (true, false) => 0.28,
        (true, true) => 0.36,
    };
    hsla(hue / 360.0, 0.65, if dark { 0.45 } else { 0.50 }, alpha)
}

/// Attention color for uncommitted changes.
pub fn pending(dark: bool) -> Hsla {
    hsla(38.0 / 360.0, 0.85, if dark { 0.60 } else { 0.48 }, 1.0)
}

/// A color of its own for each author, the same every time: the hue comes
/// from the name, so people are told apart at a glance.
pub fn author_color(name: &str, dark: bool) -> Hsla {
    // FNV-1a: small, stable across runs and systems.
    let mut h: u32 = 0x811c_9dc5;
    for b in name.trim().to_lowercase().bytes() {
        h = (h ^ u32::from(b)).wrapping_mul(0x0100_0193);
    }
    let hue = (h % 360) as f32 / 360.0;
    if dark {
        hsla(hue, 0.45, 0.42, 1.0)
    } else {
        hsla(hue, 0.50, 0.48, 1.0)
    }
}

/// Up to two initials of a name: "Ana María Pérez" gives "AM", "octo"
/// gives "O".
pub fn initials(name: &str) -> String {
    name.split(|c: char| c.is_whitespace() || c == '.' || c == '-' || c == '_')
        .filter_map(|w| w.chars().find(|c| c.is_alphanumeric()))
        .take(2)
        .flat_map(char::to_uppercase)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initials_of_names() {
        assert_eq!(initials("Ana María Pérez"), "AM");
        assert_eq!(initials("octo"), "O");
        assert_eq!(initials("john.doe"), "JD");
        assert_eq!(initials("  "), "");
    }

    #[test]
    fn author_colors_are_stable() {
        assert_eq!(author_color("Ana", true), author_color(" ana ", true));
        assert_ne!(author_color("Ana", true), author_color("Bruno", true));
    }
}
