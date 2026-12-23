//! The edge after the branch names: dragging it makes them wider or
//! narrower, a double click puts the usual width back. The width is the
//! same in every repository.

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::RepoView;
use super::branch_col::LABEL_WIDTH;
use crate::state::{settings, t, update_settings};

/// How narrow and how wide the branch names can be.
const RANGE: (f32, f32) = (96.0, 480.0);
/// Width of the strip that takes the pointer, around the edge.
const GRIP: f32 = 9.0;

/// What is dragged: the edge of one repository view.
#[derive(Clone)]
pub struct DraggedEdge {
    repo: EntityId,
}

/// Nothing follows the pointer: the column itself moves.
struct NoPreview;

impl Render for NoPreview {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

impl RepoView {
    /// Width of the branch column.
    pub(super) fn labels_width(&self, cx: &App) -> f32 {
        self.labels_drag.unwrap_or_else(|| {
            settings(cx)
                .graph_labels
                .map_or(LABEL_WIDTH, |w| (w as f32).clamp(RANGE.0, RANGE.1))
        })
    }

    /// Saves the width once the pointer lets go, wherever that was.
    pub(super) fn keep_labels_width(&mut self, cx: &mut Context<Self>) {
        if cx.has_active_drag() {
            return;
        }
        if let Some(width) = self.labels_drag.take() {
            update_settings(cx, |s| s.graph_labels = Some(width.round() as u32));
        }
    }

    pub(super) fn drag_labels_edge(
        &mut self,
        e: &DragMoveEvent<DraggedEdge>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if e.drag(cx).repo != cx.entity_id() {
            return;
        }
        let x = f32::from(e.event.position.x - e.bounds.left());
        self.labels_drag = Some(x.clamp(RANGE.0, RANGE.1));
        cx.notify();
    }

    /// The edge to drag, over the rows.
    pub(super) fn labels_edge(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (line, strong) = (theme.border, theme.primary);
        let tip = t(cx, "graph-edge-labels");
        let dragged = DraggedEdge {
            repo: cx.entity_id(),
        };
        div()
            .id("graph-edge")
            .group("graph-edge")
            .absolute()
            .top_0()
            .bottom_0()
            .left(px(self.labels_width(cx) - GRIP / 2.0))
            .w(px(GRIP))
            .flex()
            .justify_center()
            .block_mouse_except_scroll()
            .cursor_col_resize()
            .child(
                div()
                    .w(px(1.0))
                    .h_full()
                    .bg(line)
                    .group_hover("graph-edge", |s| s.bg(strong)),
            )
            .when(!cx.has_active_drag(), |d| {
                d.tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
            })
            .on_drag(dragged, |_, _, _, cx| cx.new(|_| NoPreview))
            .on_click(cx.listener(|this, e: &ClickEvent, _, cx| {
                if e.click_count() >= 2 {
                    this.labels_drag = None;
                    update_settings(cx, |s| s.graph_labels = None);
                    cx.notify();
                }
            }))
    }
}
