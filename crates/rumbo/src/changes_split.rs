//! The line between the files not staged (above) and the staged ones
//! (below): dragging it up or down gives one list more room, a double click
//! puts it back in the middle. It stays there in every repository.

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::ChangesPanel;
use crate::state::{settings, t, update_settings};

/// The part of the height the list above can take.
const RANGE: (f32, f32) = (0.1, 0.9);
const MIDDLE: f32 = 0.5;
/// Height of the strip that takes the pointer, around the line.
const GRIP: f32 = 9.0;

/// What is dragged: the line of one panel.
#[derive(Clone)]
pub struct DraggedLine {
    panel: EntityId,
}

/// Nothing follows the pointer: the line itself moves.
struct NoPreview;

impl Render for NoPreview {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

impl ChangesPanel {
    /// The part of the height of the list above.
    pub(super) fn split(&self, cx: &App) -> f32 {
        self.split_drag.unwrap_or_else(|| {
            settings(cx)
                .changes_split
                .map_or(MIDDLE, |p| (p as f32 / 100.0).clamp(RANGE.0, RANGE.1))
        })
    }

    /// Saves the place once the pointer lets go, wherever that was.
    pub(super) fn keep_split(&mut self, cx: &mut Context<Self>) {
        if cx.has_active_drag() {
            return;
        }
        if let Some(part) = self.split_drag.take() {
            update_settings(cx, |s| {
                s.changes_split = Some((part * 100.0).round() as u32)
            });
        }
    }

    pub(super) fn drag_split(
        &mut self,
        e: &DragMoveEvent<DraggedLine>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let height = f32::from(e.bounds.size.height);
        if e.drag(cx).panel != cx.entity_id() || height <= 0.0 {
            return;
        }
        let y = f32::from(e.event.position.y - e.bounds.top());
        self.split_drag = Some((y / height).clamp(RANGE.0, RANGE.1));
        cx.notify();
    }

    pub(super) fn split_line(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (line, handle, strong) = (theme.border, theme.muted_foreground, theme.primary);
        let tip = t(cx, "changes-split");
        let dragged = DraggedLine {
            panel: cx.entity_id(),
        };
        div()
            .id("changes-split")
            .group("changes-split")
            .relative()
            .flex_none()
            .w_full()
            .h(px(GRIP))
            .flex()
            .items_center()
            .justify_center()
            .cursor_row_resize()
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .top(px((GRIP - 1.0) / 2.0))
                    .h(px(1.0))
                    .bg(line)
                    .group_hover("changes-split", |s| s.bg(strong)),
            )
            // Something to grab, so it shows that it moves.
            .child(
                div()
                    .w(px(32.0))
                    .h(px(3.0))
                    .rounded_full()
                    .bg(handle)
                    .group_hover("changes-split", |s| s.bg(strong)),
            )
            .when(!cx.has_active_drag(), |d| {
                d.tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
            })
            .on_drag(dragged, |_, _, _, cx| cx.new(|_| NoPreview))
            .on_click(cx.listener(|this, e: &ClickEvent, _, cx| {
                if e.click_count() >= 2 {
                    this.split_drag = None;
                    update_settings(cx, |s| s.changes_split = None);
                    cx.notify();
                }
            }))
    }
}
