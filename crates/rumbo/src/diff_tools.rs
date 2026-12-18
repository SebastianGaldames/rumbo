//! Pieces shared by the diff headers: the "changes only / whole file"
//! switch, the button that enlarges the diff, whole-file rows, and the
//! marks of changed lines in the file editor.

use std::cell::RefCell;
use std::collections::HashSet;
use std::ops::Range;
use std::rc::Rc;

use gpui_kit::component::button::{Button, ButtonGroup, ButtonVariants as _};
use gpui_kit::component::input::{LineDecoration, LineDecorationProvider};
use gpui_kit::component::{ActiveTheme as _, Icon, Selectable as _, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use rumbo_diff::{Kind, RichLine, Row};

use crate::actions::ToggleDiffSize;
use crate::icons;
use crate::state::t;
use crate::theme::diff_bg;

/// The "changes only / whole file" switch.
pub fn mode_toggle(
    id: &'static str,
    whole: bool,
    labels: bool,
    cx: &App,
    on_change: impl Fn(&bool, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    ButtonGroup::new(id)
        .outline()
        .xsmall()
        .child(
            Button::new("changes-only")
                .icon(Icon::new(icons::CHANGES_ONLY))
                .when(labels, |b| b.label(t(cx, "diff-changes-only")))
                .tooltip(t(cx, "diff-changes-only"))
                .selected(!whole),
        )
        .child(
            Button::new("whole-file")
                .icon(Icon::new(icons::WHOLE_FILE))
                .when(labels, |b| b.label(t(cx, "diff-whole-file")))
                .tooltip(t(cx, "diff-whole-file"))
                .selected(whole),
        )
        .on_click(move |clicked: &Vec<usize>, window, cx| {
            on_change(&clicked.contains(&1), window, cx)
        })
}

/// The button that enlarges the diff (or brings it back). `focus` must be
/// inside the repository view: the action starts from there.
pub fn expand_button(id: &'static str, big: bool, focus: FocusHandle, cx: &App) -> Button {
    Button::new(id)
        .ghost()
        .xsmall()
        .icon(Icon::new(if big { icons::SHRINK } else { icons::EXPAND }))
        .tooltip(t(cx, if big { "diff-shrink" } else { "diff-expand" }))
        .on_click(move |_, window, cx| {
            window.focus(&focus, cx);
            window.dispatch_action(Box::new(ToggleDiffSize), cx);
        })
}

/// Every line of a file diff, nothing folded.
pub fn full_rows(lines: &[RichLine]) -> Vec<Row> {
    lines.iter().cloned().map(Row::Line).collect()
}

/// Changed lines of the text in the editor, compared with the file it
/// started from: rows added or changed, and rows right after removed ones.
#[derive(Default)]
pub struct ChangeMarks {
    added: RefCell<HashSet<usize>>,
    removed_before: RefCell<HashSet<usize>>,
}

impl ChangeMarks {
    /// Compares `base` with `text` again.
    pub fn update(&self, base: &str, text: &str) {
        let mut added = HashSet::new();
        let mut removed = HashSet::new();
        let mut pending_removed = false;
        let mut last_new = 0;
        for line in rumbo_diff::lines(base, text) {
            match line.kind {
                Kind::Removed => pending_removed = true,
                Kind::Added | Kind::Same => {
                    let row = line.new.unwrap_or(1) - 1;
                    last_new = row + 1;
                    if line.kind == Kind::Added {
                        added.insert(row);
                    }
                    if pending_removed {
                        removed.insert(row);
                        pending_removed = false;
                    }
                }
            }
        }
        if pending_removed {
            removed.insert(last_new);
        }
        *self.added.borrow_mut() = added;
        *self.removed_before.borrow_mut() = removed;
    }
}

impl LineDecorationProvider for ChangeMarks {
    fn line_decorations(&self, rows: Range<usize>, cx: &App) -> Vec<LineDecoration> {
        let dark = cx.theme().is_dark();
        let added = self.added.borrow();
        let removed = self.removed_before.borrow();
        let red = crate::theme::change_color(rumbo_core::ChangeKind::Deleted, dark);
        rows.filter_map(|r| {
            let a = added.contains(&r);
            let d = removed.contains(&r);
            if !a && !d {
                return None;
            }
            let mut deco = LineDecoration::new(r);
            if a {
                deco = deco.with_background(diff_bg(true, dark, false));
            }
            if d {
                deco = deco.with_gutter_icon("icons/minus.svg", red);
            }
            Some(deco)
        })
        .collect()
    }

    fn has_gutter_icons(&self) -> bool {
        true
    }
}

/// Shared handle to the marks of one editor.
pub type Marks = Rc<ChangeMarks>;
