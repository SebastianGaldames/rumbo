//! Paints the lanes and nodes of one graph row.

use gpui_kit::*;
use rumbo_graph::{Row, Slot};

use crate::theme::slot_color;

pub const ROW_HEIGHT: f32 = 28.0;
pub const LANE_WIDTH: f32 = 16.0;
pub const LEFT_PAD: f32 = 14.0;
const NODE: f32 = 9.0;
const LINE: f32 = 2.0;
/// Opacity of lines and nodes of merged branches.
const DIM: f32 = 0.38;
/// Starting opacity of the fading line from a node to its message.
const TRAIL: f32 = 0.6;

/// Width of the graph column for `lanes` lanes.
pub fn graph_width(lanes: usize) -> f32 {
    LEFT_PAD * 2.0 + lanes.saturating_sub(1) as f32 * LANE_WIDTH
}

fn lane_x(origin: Pixels, lane: usize) -> Pixels {
    origin + px(LEFT_PAD + lane.min(rumbo_graph::MAX_LANES - 1) as f32 * LANE_WIDTH)
}

fn stroke(window: &mut Window, from: Point<Pixels>, to: Point<Pixels>, color: Hsla) {
    let mut b = PathBuilder::stroke(px(LINE));
    b.move_to(from);
    if from.x == to.x {
        b.line_to(to);
    } else {
        let m = (from.y + to.y) / 2.0;
        b.cubic_bezier_to(to, point(from.x, m), point(to.x, m));
    }
    if let Ok(path) = b.build() {
        window.paint_path(path, color);
    }
}

fn dot(window: &mut Window, center: Point<Pixels>, size: f32, color: Hsla) {
    window.paint_quad(
        fill(
            Bounds::centered_at(center, gpui_kit::size(px(size), px(size))),
            color,
        )
        .corner_radii(px(size / 2.0)),
    );
}

fn ring(window: &mut Window, center: Point<Pixels>, size: f32, color: Hsla, inside: Hsla) {
    dot(window, center, size, color);
    dot(window, center, size - 2.0 * LINE - 0.5, inside);
}

/// What to draw for one commit row.
pub struct CommitPaint {
    pub row: Row,
    pub head: bool,
    pub merge: bool,
    /// Color of the line from the branch column to the node, if the row has
    /// a label.
    pub connector: Option<Hsla>,
}

/// The lanes and node of a commit row.
pub fn commit_cell(
    paint: CommitPaint,
    width: f32,
    dark: bool,
    background: Hsla,
) -> impl IntoElement + use<> {
    let CommitPaint {
        row,
        head,
        merge,
        connector,
    } = paint;
    let fade = |slot: Slot, dim: bool| {
        let c = slot_color(slot, dark);
        if dim { c.opacity(DIM) } else { c }
    };
    // Lines of a dimmed commit are dimmed; lines just passing by keep their
    // own look unless they belong to a dimmed branch, which we cannot know
    // here, so they stay full.
    let incoming: Vec<_> = row
        .incoming
        .iter()
        .map(|&(l, s)| (l, fade(s, row.dimmed)))
        .collect();
    let outgoing: Vec<_> = row
        .outgoing
        .iter()
        .map(|&(l, s)| (l, fade(s, row.dimmed)))
        .collect();
    let through: Vec<_> = row
        .through
        .iter()
        .map(|&(l, s)| (l, fade(s, false)))
        .collect();
    let node_color = fade(row.slot, row.dimmed);
    let lane = row.lane;
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let x = |l| lane_x(bounds.origin.x, l);
            let top = bounds.origin.y;
            let bottom = top + px(ROW_HEIGHT);
            let node = point(x(lane), top + px(ROW_HEIGHT / 2.0));
            if let Some(c) = connector {
                let h = px(1.5);
                window.paint_quad(fill(
                    Bounds::new(
                        point(bounds.origin.x, node.y - h / 2.0),
                        gpui_kit::size(node.x - bounds.origin.x, h),
                    ),
                    c,
                ));
            }
            // A line from the node towards the message, in the branch's color,
            // fading out: tells which branch the row's message belongs to.
            let end = bounds.origin.x + bounds.size.width;
            if end > node.x {
                let h = px(1.5);
                window.paint_quad(fill(
                    Bounds::new(
                        point(node.x, node.y - h / 2.0),
                        gpui_kit::size(end - node.x, h),
                    ),
                    linear_gradient(
                        90.0,
                        linear_color_stop(node_color.opacity(node_color.a * TRAIL), 0.0),
                        linear_color_stop(node_color.opacity(0.0), 1.0),
                    ),
                ));
            }
            for &(l, c) in &through {
                stroke(window, point(x(l), top), point(x(l), bottom), c);
            }
            for &(l, c) in &incoming {
                stroke(window, point(x(l), top), node, c);
            }
            for &(l, c) in &outgoing {
                stroke(window, node, point(x(l), bottom), c);
            }
            if head {
                ring(window, node, NODE + 5.0, node_color, background);
                dot(window, node, 4.0, node_color);
            } else if merge {
                ring(window, node, NODE, node_color, background);
            } else {
                dot(window, node, NODE, node_color);
            }
        },
    )
    .flex_none()
    .w(px(width))
    .h(px(ROW_HEIGHT))
}

/// A folded run: lanes pass straight, the folded lane is dotted.
pub fn fold_cell(first: &Row, width: f32, dark: bool) -> impl IntoElement + use<> {
    let through: Vec<_> = first
        .through
        .iter()
        .map(|&(l, s)| (l, slot_color(s, dark)))
        .collect();
    let lane = first.lane;
    let color = slot_color(first.slot, dark).opacity(if first.dimmed { DIM } else { 1.0 });
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let x = |l| lane_x(bounds.origin.x, l);
            let top = bounds.origin.y;
            let bottom = top + px(ROW_HEIGHT);
            for &(l, c) in &through {
                stroke(window, point(x(l), top), point(x(l), bottom), c);
            }
            let mut y = top + px(2.0);
            while y < bottom {
                dot(window, point(x(lane), y + px(1.5)), 3.0, color);
                y += px(6.0);
            }
        },
    )
    .flex_none()
    .w(px(width))
    .h(px(ROW_HEIGHT))
}

/// A lone node, for search results and the uncommitted changes row.
pub fn node_cell(
    lane: usize,
    color: Hsla,
    hollow: bool,
    width: f32,
    background: Hsla,
) -> impl IntoElement + use<> {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let node = point(
                lane_x(bounds.origin.x, lane),
                bounds.origin.y + px(ROW_HEIGHT / 2.0),
            );
            if hollow {
                ring(window, node, NODE + 1.0, color, background);
            } else {
                dot(window, node, NODE, color);
            }
        },
    )
    .flex_none()
    .w(px(width))
    .h(px(ROW_HEIGHT))
}
