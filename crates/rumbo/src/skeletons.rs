//! Placeholders shown while something loads: grey bars shaped like what is
//! coming (lines of text, rows of a list, the graph), instead of a spinner.
//! Spinners stay only next to an operation that reports its progress
//! (fetching, pushing, cloning, waiting for a sign-in).

use gpui_kit::component::skeleton::Skeleton;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

/// Widths of text lines, as fractions, so the block looks like prose or code.
const LINE_WIDTHS: [f32; 7] = [0.92, 0.78, 0.85, 0.6, 0.88, 0.7, 0.45];
/// Widths of a list row's title, in pixels.
const TITLE_WIDTHS: [f32; 5] = [180.0, 240.0, 150.0, 210.0, 170.0];

/// `n` lines of text, inside some padding: a diff, a description, a list
/// of files.
pub fn lines(n: usize) -> AnyElement {
    v_flex()
        .w_full()
        .p_4()
        .gap_2p5()
        .children((0..n).map(|i| {
            Skeleton::new()
                .h_3()
                .rounded_sm()
                .w(relative(LINE_WIDTHS[i % LINE_WIDTHS.len()]))
        }))
        .into_any_element()
}

/// `n` rows of a list: a circle, a title and a shorter line under it
/// (repositories, pull requests, accounts).
pub fn list(n: usize) -> AnyElement {
    v_flex()
        .w_full()
        .p_2()
        .gap_1()
        .children((0..n).map(|i| {
            h_flex()
                .gap_3()
                .px_2()
                .py_1p5()
                .child(Skeleton::new().size_6().flex_none().rounded_full())
                .child(
                    v_flex()
                        .flex_1()
                        .gap_1p5()
                        .child(
                            Skeleton::new()
                                .h_3()
                                .rounded_sm()
                                .w(px(TITLE_WIDTHS[i % TITLE_WIDTHS.len()])),
                        )
                        .child(
                            Skeleton::new()
                                .secondary()
                                .h_2p5()
                                .rounded_sm()
                                .w(px(110.0)),
                        ),
                )
        }))
        .into_any_element()
}

/// `n` rows of the branch graph: a node on its line and a commit message.
pub fn graph(n: usize) -> AnyElement {
    v_flex()
        .w_full()
        .pt_2()
        .children((0..n).map(|i| {
            h_flex()
                .h(px(32.0))
                .px_4()
                .gap_3()
                .child(div().w(px(130.0)).flex_none().when(i % 4 == 0, |d| {
                    d.child(Skeleton::new().secondary().h_4().w(px(80.0)).rounded_md())
                }))
                .child(Skeleton::new().size_4().flex_none().rounded_full())
                .child(
                    Skeleton::new()
                        .h_3()
                        .rounded_sm()
                        .w(relative(LINE_WIDTHS[i % LINE_WIDTHS.len()] * 0.6)),
                )
        }))
        .into_any_element()
}

/// One short bar, for a cell of a table.
pub fn bar(width: f32) -> Skeleton {
    Skeleton::new().h_3().rounded_sm().w(px(width))
}
