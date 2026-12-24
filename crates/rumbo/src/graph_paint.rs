//! Paints the lanes and nodes of one graph row.

use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rumbo_graph::{Row, Slot};

use crate::theme::slot_color;

pub const ROW_HEIGHT: f32 = 28.0;
pub const LANE_WIDTH: f32 = 16.0;
pub const LEFT_PAD: f32 = 14.0;
const NODE: f32 = 9.0;
const LINE: f32 = 2.0;
/// Opacity of the lines between the commits of merged branches. The commit
/// itself (picture, ring, line to its message) stays whole: faded, the
/// pictures look broken.
const DIM: f32 = 0.38;
/// Opacity of the line from a node to its message: where it starts and
/// where it reaches the message.
const TRAIL: (f32, f32) = (1.0, 0.2);
/// How far that line goes past the column, into the gap before the message.
const REACH: f32 = 5.0;
/// Diameter of the author's circle on a commit node.
pub const AVATAR: f32 = 18.0;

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
    /// Who made the commit, drawn on its node (merges keep a plain ring).
    pub author: Option<Author>,
    /// The dotted line from the uncommitted changes row down to the current
    /// commit: its lane and color, and whether it ends at this row's node
    /// (the current commit) or passes the whole row.
    pub wip: Option<Wip>,
}

/// See [`CommitPaint::wip`].
#[derive(Clone, Copy)]
pub struct Wip {
    pub lane: usize,
    pub color: Hsla,
    pub ends_here: bool,
}

/// A dotted vertical line on `x` from `from` to `to`.
fn dotted(window: &mut Window, x: Pixels, from: Pixels, to: Pixels, color: Hsla) {
    let mut y = from;
    while y < to {
        dot(window, point(x, y + px(1.5)), 3.0, color);
        y += px(6.0);
    }
}

/// An author's circle: initials on their own color, name on hover.
#[derive(Clone)]
pub struct Author {
    /// Their GitHub picture, when found; else the initials show.
    pub picture: Option<std::path::PathBuf>,
    pub name: SharedString,
    pub initials: SharedString,
    pub color: Hsla,
}

/// The lanes and node of a commit row. `id` tells rows apart (for the
/// author's tooltip).
pub fn commit_cell(
    id: usize,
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
        author,
        wip,
    } = paint;
    // Merges keep their ring: the author is the one of the merged commits.
    let author = author.filter(|_| !merge);
    let avatar_color = author.as_ref().map(|a| a.color);
    let fade = |slot: Slot, dim: bool| {
        let c = slot_color(slot, dark);
        if dim { c.opacity(DIM) } else { c }
    };
    // A line looks the same from one commit down to the next.
    let from_above = |l: usize| row.dimmed_lanes.contains(&l);
    let incoming: Vec<_> = row
        .incoming
        .iter()
        .map(|&(l, s)| (l, fade(s, from_above(l))))
        .collect();
    let outgoing: Vec<_> = row
        .outgoing
        .iter()
        .map(|&(l, s)| (l, fade(s, row.dimmed)))
        .collect();
    let through: Vec<_> = row
        .through
        .iter()
        .map(|&(l, s)| (l, fade(s, from_above(l))))
        .collect();
    let node_color = fade(row.slot, false);
    let lane = row.lane;
    let lanes = canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let x = |l| lane_x(bounds.origin.x, l);
            let top = bounds.origin.y;
            let bottom = top + px(ROW_HEIGHT);
            let node = point(x(lane), top + px(ROW_HEIGHT / 2.0));
            if let Some(w) = wip {
                let end = if w.ends_here { node.y } else { bottom };
                dotted(window, x(w.lane), top, end, w.color);
            }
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
            let end = bounds.origin.x + bounds.size.width + px(REACH);
            if end > node.x {
                let h = px(2.0);
                window.paint_quad(fill(
                    Bounds::new(
                        point(node.x, node.y - h / 2.0),
                        gpui_kit::size(end - node.x, h),
                    ),
                    linear_gradient(
                        90.0,
                        linear_color_stop(node_color.opacity(node_color.a * TRAIL.0), 0.0),
                        linear_color_stop(node_color.opacity(node_color.a * TRAIL.1), 1.0),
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
            if let Some(fill_color) = avatar_color {
                // The branch's ring around the author's circle; the current
                // commit gets a second, outer ring.
                if head {
                    ring(window, node, AVATAR + 9.0, node_color, background);
                }
                dot(window, node, AVATAR + 4.0, node_color);
                dot(window, node, AVATAR, fill_color);
            } else if head {
                ring(window, node, NODE + 5.0, node_color, background);
                dot(window, node, 4.0, node_color);
            } else if merge {
                ring(window, node, NODE, node_color, background);
            } else {
                dot(window, node, NODE, node_color);
            }
        },
    )
    .absolute()
    .inset_0();
    // The initials sit on the painted circle, and carry the author's name
    // as a tooltip.
    let left = LEFT_PAD + lane.min(rumbo_graph::MAX_LANES - 1) as f32 * LANE_WIDTH - AVATAR / 2.0;
    div()
        .relative()
        .flex_none()
        .w(px(width))
        .h(px(ROW_HEIGHT))
        .child(lanes)
        .when_some(author, |d, a| {
            let name = a.name.clone();
            d.child(
                div()
                    .id(("avatar", id))
                    .absolute()
                    .left(px(left))
                    .top(px((ROW_HEIGHT - AVATAR) / 2.0))
                    .size(px(AVATAR))
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(8.5))
                    .font_weight(FontWeight::BOLD)
                    .text_color(gpui_kit::white().opacity(0.95))
                    .map(|d| match a.picture {
                        Some(file) => d
                            .overflow_hidden()
                            .child(img(file).size(px(AVATAR)).rounded_full()),
                        None => d.child(a.initials),
                    })
                    .tooltip(move |window, cx| Tooltip::new(name.clone()).build(window, cx)),
            )
        })
}

/// A folded run: lanes pass straight, the folded lane is dotted.
pub fn fold_cell(first: &Row, width: f32, dark: bool) -> impl IntoElement + use<> {
    let through: Vec<_> = first
        .through
        .iter()
        .map(|&(l, s)| {
            let dim = first.dimmed_lanes.contains(&l);
            (l, slot_color(s, dark).opacity(if dim { DIM } else { 1.0 }))
        })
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
            dotted(window, x(lane), top + px(2.0), bottom, color);
        },
    )
    .flex_none()
    .w(px(width))
    .h(px(ROW_HEIGHT))
}

/// The uncommitted changes row: a ring on the current commit's lane and a
/// dotted line down to it.
pub fn wip_cell(
    lane: usize,
    color: Hsla,
    width: f32,
    background: Hsla,
) -> impl IntoElement + use<> {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let x = lane_x(bounds.origin.x, lane);
            let center = bounds.origin.y + px(ROW_HEIGHT / 2.0);
            dotted(window, x, center, bounds.origin.y + px(ROW_HEIGHT), color);
            ring(window, point(x, center), NODE + 1.0, color, background);
        },
    )
    .flex_none()
    .w(px(width))
    .h(px(ROW_HEIGHT))
}

/// A lone node, for search results.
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
