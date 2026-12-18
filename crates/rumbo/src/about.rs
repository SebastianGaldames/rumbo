//! "About Rumbo": version, license, where the code lives, and the licenses
//! of the software Rumbo is built with.

use std::rc::Rc;

use gpui_kit::component::button::Button;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{ActiveTheme as _, Sizable as _, WindowExt as _, h_flex, v_flex};
use gpui_kit::*;

use crate::state::{t, ta};

const VERSION: &str = env!("CARGO_PKG_VERSION");
const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");
/// Made by `cargo about` (see `about.toml`); installers regenerate it.
const NOTICES: &str = include_str!("../../../assets/licenses/THIRD-PARTY-NOTICES.txt");

pub fn open(window: &mut Window, cx: &mut App) {
    let title = t(cx, "about-title");
    window.open_dialog(cx, move |dialog, _, cx| {
        let muted_fg = cx.theme().muted_foreground;
        dialog
            .w(px(440.0))
            .title(SharedString::from(title.clone()))
            .child(
                v_flex()
                    .items_center()
                    .gap_2()
                    .pb_2()
                    .child(img(crate::icons::APP_ICON_LARGE).size(px(64.0)))
                    .child(div().text_xl().font_weight(FontWeight::BOLD).child("Rumbo"))
                    .child(div().text_sm().text_color(muted_fg).child(ta(
                        cx,
                        "about-version",
                        [("version", VERSION.into())],
                    )))
                    .child(div().text_sm().text_center().child(t(cx, "start-tagline")))
                    .child(
                        div()
                            .text_xs()
                            .text_color(muted_fg)
                            .child(t(cx, "about-license")),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .pt_2()
                            .child(
                                Button::new("about-code")
                                    .small()
                                    .outline()
                                    .label(t(cx, "about-code"))
                                    .tooltip(REPOSITORY)
                                    .on_click(|_, _, cx| cx.open_url(REPOSITORY)),
                            )
                            .child(
                                Button::new("about-notices")
                                    .small()
                                    .outline()
                                    .label(t(cx, "about-notices"))
                                    .on_click(|_, window, cx| {
                                        window.close_dialog(cx);
                                        open_notices(window, cx);
                                    }),
                            ),
                    ),
            )
    });
}

/// The third-party license texts, in a scrolling list (they are long).
fn open_notices(window: &mut Window, cx: &mut App) {
    let title = t(cx, "about-notices");
    let lines: Rc<Vec<SharedString>> = Rc::new(
        NOTICES
            .lines()
            .map(|l| SharedString::from(l.to_string()))
            .collect(),
    );
    let scroll = UniformListScrollHandle::new();
    window.open_dialog(cx, move |dialog, window, cx| {
        let mono = cx.theme().mono_font_family.clone();
        let lines = lines.clone();
        let count = lines.len();
        let list = uniform_list("notices", count, move |range, _, _| {
            range
                .map(|i| {
                    div()
                        .h(px(18.0))
                        .whitespace_nowrap()
                        .child(lines[i].clone())
                })
                .collect()
        })
        .track_scroll(&scroll)
        .size_full()
        .font_family(mono)
        .text_xs();
        let height = (window.viewport_size().height * 0.7).min(px(640.0));
        dialog
            .w(px(720.0))
            .title(SharedString::from(title.clone()))
            .child(
                div()
                    .relative()
                    .h(height)
                    .child(list)
                    .vertical_scrollbar(&scroll),
            )
    });
}
