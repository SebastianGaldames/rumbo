//! The left column folded into a strip of icons, one per section. An icon
//! unfolds the column with its section open. Folded or not is the same in
//! every repository and kept in the settings.

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{
    ActiveTheme as _, Icon, IconName, Selectable as _, Sizable as _, WindowExt as _, h_flex, v_flex,
};
use gpui_kit::*;

use super::section_table::section_title;
use super::{RepoView, Section};
use crate::state::{settings, t, update_settings};

const WIDTH: f32 = 44.0;
/// Diameter of the arrow on the edge.
const ARROW: f32 = 22.0;

fn section_icon(section: Section) -> Icon {
    Icon::new(match section {
        Section::Changes => crate::icons::CHANGES_ONLY,
        Section::Branches => crate::icons::BRANCH,
        Section::PullRequests => crate::icons::PULL_REQUEST,
        Section::Stash => crate::icons::STASH,
        Section::Tags => crate::icons::TAG,
        Section::Tasks => crate::icons::TASKS,
        Section::Actions => crate::icons::RUNS,
    })
}

impl RepoView {
    pub(super) fn left_folded(&self, cx: &App) -> bool {
        settings(cx).left_folded
    }

    pub(super) fn fold_left(&mut self, folded: bool, cx: &mut Context<Self>) {
        if self.left_folded(cx) == folded {
            return;
        }
        update_settings(cx, |s| s.left_folded = folded);
        // The edge went elsewhere, away from the mouse.
        self.left_edge = false;
        if !folded {
            // What went by while nobody could see it.
            if self.open[Section::PullRequests as usize] {
                self.ensure_prs(cx);
            }
            if self.open[Section::Actions as usize] {
                self.ensure_runs(cx);
            }
        }
        cx.notify();
    }

    /// Brings a section's header into view, once the column is drawn with
    /// it open.
    pub(super) fn scroll_to_section(
        &mut self,
        section: Section,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let anchor = ScrollAnchor::for_handle(self.left_scroll.clone());
        self.left_anchor = Some((section, anchor.clone()));
        let weak = cx.entity().downgrade();
        window.on_next_frame(move |window, cx| {
            // Drawn now: its place is known on the frame after.
            weak.update(cx, |_, cx| cx.notify()).ok();
            window.on_next_frame(move |window, cx| {
                anchor.scroll_to(window, cx);
                window.on_next_frame(move |_, cx| {
                    weak.update(cx, |this, cx| {
                        this.left_anchor = None;
                        cx.notify();
                    })
                    .ok();
                });
            });
        });
    }

    /// The arrow in the middle of the column's edge, folding or unfolding
    /// it. Seen only with the mouse on the edge, which is still dragged
    /// anywhere else along it. Goes inside the column, which is `relative`.
    pub(super) fn edge_arrow(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (bg, border, fg, hover) = (
            theme.popover,
            theme.border,
            theme.foreground,
            theme.secondary_hover,
        );
        let folded = self.left_folded(cx);
        let shown = self.left_edge;
        let weak = cx.entity().downgrade();
        // The edge belongs to the toolkit's divider, which hides the mouse
        // from what is under it: the mouse is followed from the window.
        let follow = canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, cx| {
                    // Pressed: dragging the edge, or about to click.
                    if phase != DispatchPhase::Capture || e.pressed_button.is_some() {
                        return;
                    }
                    let reach = px(if shown { ARROW / 2.0 + 2.0 } else { 5.0 });
                    let near = (e.position.x - bounds.right()).abs() <= reach
                        && e.position.y >= bounds.top()
                        && e.position.y <= bounds.bottom()
                        && !window.has_active_dialog(cx);
                    if near != shown {
                        weak.update(cx, |this, cx| {
                            this.left_edge = near;
                            cx.notify();
                        })
                        .ok();
                    }
                });
            },
        )
        .absolute()
        .inset_0();
        let (icon, tip) = if folded {
            (IconName::ChevronRight, "left-unfold")
        } else {
            (IconName::ChevronLeft, "left-fold")
        };
        let tip = t(cx, tip);
        let arrow = (shown && !self.diff_big).then(|| {
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .right(px(-ARROW / 2.0))
                .flex()
                .items_center()
                // Over the divider and what is on its other side.
                .child(deferred(
                    h_flex()
                        .id("left-arrow")
                        .size(px(ARROW))
                        .justify_center()
                        .rounded_full()
                        .border_1()
                        .border_color(border)
                        .bg(bg)
                        .shadow_md()
                        .occlude()
                        .cursor_pointer()
                        .hover(move |s| s.bg(hover))
                        .child(Icon::new(icon).xsmall().text_color(fg))
                        .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
                        .on_click(cx.listener(move |this, _, _, cx| this.fold_left(!folded, cx))),
                ))
        });
        div().absolute().inset_0().child(follow).children(arrow)
    }

    pub(super) fn render_rail(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (sidebar, border) = (theme.sidebar, theme.sidebar_border);
        let tasks = !settings(cx).jira_accounts.is_empty();
        let sections = [
            Section::Branches,
            Section::PullRequests,
            Section::Tasks,
            Section::Stash,
            Section::Tags,
            Section::Actions,
        ];
        let icons = v_flex()
            .id("left-rail")
            .size_full()
            .py_1()
            .gap_1()
            .items_center()
            .overflow_y_scroll()
            .children(
                sections
                    .into_iter()
                    .filter(|s| *s != Section::Tasks || tasks)
                    .map(|section| {
                        Button::new(("rail", section as usize))
                            .ghost()
                            .small()
                            .icon(section_icon(section))
                            .selected(self.table == Some(section))
                            .tooltip(t(cx, section_title(section)))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.show_section(section, window, cx)
                            }))
                    }),
            );
        div()
            .relative()
            .flex_none()
            .w(px(WIDTH))
            .h_full()
            .bg(crate::glass::surface(sidebar, cx))
            .border_r_1()
            .border_color(border)
            .child(icons)
            .child(self.edge_arrow(cx))
    }
}
