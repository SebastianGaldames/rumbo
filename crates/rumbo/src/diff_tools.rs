//! Pieces shared by the diff headers: the "changes only / whole file"
//! switch, the button that enlarges the diff, whole-file rows, and the
//! marks of changed lines in the file editor.

use std::cell::RefCell;
use std::collections::HashSet;
use std::ops::Range;
use std::rc::Rc;

use gpui_kit::component::button::{Button, ButtonGroup, ButtonVariants as _};
use gpui_kit::component::input::{LineDecoration, LineDecorationProvider};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{
    ActiveTheme as _, Icon, IconName, Selectable as _, Sizable as _, h_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use rumbo_core::ChangeKind;
use rumbo_diff::{Kind, RichLine, Row};

use crate::actions::ToggleDiffSize;
use crate::icons;
use crate::state::{t, ta};
use crate::theme::{change_color, diff_bg};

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

/// Shows the diff large, from a panel that only lists files. `focus` must be
/// inside the repository view: the action starts from there.
pub fn open_large(focus: &FocusHandle, window: &mut Window, cx: &mut App) {
    window.focus(focus, cx);
    window.dispatch_action(Box::new(ToggleDiffSize), cx);
}

/// The diff buttons beside the title of a side panel's files, which shows no
/// diff itself:
/// choosing "changes only" or "whole file" opens it large that way.
pub fn panel_tools(
    whole: bool,
    focus: &FocusHandle,
    cx: &App,
    on_change: impl Fn(&bool, &mut Window, &mut App) + 'static,
) -> Div {
    let from = focus.clone();
    h_flex()
        .flex_none()
        .gap_1()
        .child(mode_toggle(
            "panel-mode",
            whole,
            false,
            cx,
            move |whole: &bool, window, cx| {
                on_change(whole, window, cx);
                open_large(&from, window, cx);
            },
        ))
        .child(expand_button("panel-expand", false, focus.clone(), cx))
}

/// How many files were edited, added and deleted, each with its mark;
/// those without any are left out.
pub fn files_summary(kinds: impl Iterator<Item = ChangeKind>, cx: &App) -> Div {
    let (mut edited, mut added, mut deleted) = (0, 0, 0);
    for kind in kinds {
        match kind {
            ChangeKind::Added => added += 1,
            ChangeKind::Deleted => deleted += 1,
            _ => edited += 1,
        }
    }
    let dark = cx.theme().is_dark();
    let part = |id: &'static str, n: usize, icon: Icon, kind: ChangeKind| {
        let tip = ta(cx, id, [("count", n.into())]);
        (n > 0).then(|| {
            h_flex()
                .id(id)
                .gap_1()
                .text_color(change_color(kind, dark))
                .child(icon.xsmall())
                .child(n.to_string())
                .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
        })
    };
    let edit = Icon::new(icons::EDIT);
    h_flex()
        .gap_3()
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .children(part("files-edited", edited, edit, ChangeKind::Modified))
        .children(part(
            "files-added",
            added,
            Icon::new(IconName::Plus),
            ChangeKind::Added,
        ))
        .children(part(
            "files-deleted",
            deleted,
            Icon::new(IconName::Minus),
            ChangeKind::Deleted,
        ))
}

/// The pencil of a file's row: opens that file large.
pub fn file_button(
    index: usize,
    cx: &App,
    on_click: impl Fn(&mut Window, &mut App) + 'static,
) -> Button {
    Button::new(("open-file", index))
        .ghost()
        .xsmall()
        .icon(Icon::new(icons::EDIT))
        .tooltip(t(cx, "diff-open-file"))
        .on_click(move |_, window, cx| {
            cx.stop_propagation();
            on_click(window, cx)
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
