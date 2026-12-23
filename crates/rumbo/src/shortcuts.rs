//! The list of keyboard shortcuts (`Mod+/`).

use gpui_kit::component::kbd::Kbd;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{ActiveTheme as _, WindowExt as _, h_flex, v_flex};
use gpui_kit::*;

use crate::actions::m;
use crate::changes::shortcut_text;
use crate::state::t;

/// Keys and the message id that describes them.
type Row = (Vec<&'static str>, &'static str);

/// Groups of rows, with the group's message id.
fn groups() -> Vec<(&'static str, Vec<Row>)> {
    vec![
        (
            "shortcuts-general",
            vec![
                (vec![m!("o")], "sc-open"),
                (vec![m!("shift-o")], "sc-clone"),
                (vec![m!("shift-n")], "sc-create"),
                (vec![m!("t")], "sc-new-tab"),
                (vec![m!("w")], "sc-close-tab"),
                (vec!["ctrl-tab", "ctrl-shift-tab"], "sc-next-tab"),
                (vec![m!("1")], "sc-goto-tab"),
                (vec![m!("k")], "sc-palette"),
                (vec![m!("shift-j")], "sc-board"),
                (vec![m!("/")], "sc-shortcuts"),
                (vec!["f5"], "sc-reload"),
            ],
        ),
        (
            "shortcuts-navigation",
            vec![
                (vec![m!("alt-1"), m!("alt-5")], "sc-sections"),
                (vec!["up", "down"], "sc-move"),
                (vec!["enter"], "sc-open-item"),
                (vec!["escape"], "sc-close-panel"),
                (vec![m!("f")], "sc-search"),
                (vec![m!("shift-m")], "sc-expand-diff"),
            ],
        ),
        (
            "shortcuts-changes",
            vec![
                (vec!["space"], "sc-toggle-stage"),
                (vec![m!("shift-a")], "sc-stage-all"),
                (vec![m!("enter")], "sc-commit"),
                (vec![m!("shift-enter")], "sc-amend"),
                (vec![m!("shift-backspace")], "sc-discard"),
                (vec![m!("s")], "sc-save"),
            ],
        ),
        (
            "shortcuts-branches",
            vec![
                (vec![m!("b")], "sc-switch-branch"),
                (vec![m!("shift-b")], "sc-new-branch"),
                (vec![m!("shift-f")], "sc-fetch"),
                (vec![m!("shift-l")], "sc-pull"),
                (vec![m!("shift-p")], "sc-push"),
                (vec![m!("shift-s")], "sc-stash"),
            ],
        ),
        (
            "shortcuts-conflicts",
            vec![
                (vec!["alt-up", "alt-down"], "sc-conflict-move"),
                (vec!["alt-1"], "sc-use-mine"),
                (vec!["alt-2"], "sc-use-theirs"),
                (vec!["alt-3"], "sc-use-both"),
            ],
        ),
    ]
}

pub fn open(window: &mut Window, cx: &mut App) {
    let title = t(cx, "shortcuts-title");
    let scroll = ScrollHandle::new();
    window.open_dialog(cx, move |dialog, _, cx| {
        let theme = cx.theme();
        let (muted_fg, border) = (theme.muted_foreground, theme.border);
        let mut col = v_flex().gap_4();
        for (group, rows) in groups() {
            let mut list = v_flex().gap_1();
            for (keys, label) in rows {
                list = list.child(
                    h_flex()
                        .gap_3()
                        .py_0p5()
                        .child(div().flex_1().text_sm().child(t(cx, label)))
                        .children(keys.into_iter().map(|k| Kbd::label(shortcut_text(k)))),
                );
            }
            col = col.child(
                v_flex()
                    .gap_1p5()
                    .child(
                        div()
                            .pb_1()
                            .border_b_1()
                            .border_color(border)
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(muted_fg)
                            .child(t(cx, group).to_uppercase()),
                    )
                    .child(list),
            );
        }
        dialog
            .w(px(520.0))
            .title(SharedString::from(title.clone()))
            .child(
                div()
                    .relative()
                    .max_h(px(520.0))
                    .child(
                        div()
                            .id("shortcut-list")
                            .max_h(px(520.0))
                            .overflow_y_scroll()
                            .track_scroll(&scroll)
                            .pr_3()
                            .child(col),
                    )
                    .vertical_scrollbar(&scroll),
            )
    });
}
