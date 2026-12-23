//! The branch column of the graph (one label per row, with marks for
//! "on this computer" and "on a remote"), the "+N" list of the other labels,
//! and dragging a branch onto another branch or onto the pull request
//! section. Dropping only opens a menu; every choice asks before doing
//! anything.

use gpui_kit::component::menu::{ContextMenuExt as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{ActiveTheme as _, Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use rumbo_core::{Ref, RefKind};
use rumbo_graph::Graph;
use rumbo_graph::labels::{LabelKind, RefLabel};

use super::RepoView;
use super::repo_ops::{AfterPush, on_branch_name};
use crate::icons;
use crate::ops::confirm;
use crate::state::{t, ta};
use crate::theme::slot_color;

/// Width of the branch column, until the person drags its edge.
pub const LABEL_WIDTH: f32 = 184.0;

/// A branch: the ref name git operations use (`main`, `origin/x`) and the
/// local branch name it stands for (`x`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BranchRef {
    pub name: String,
    pub branch: String,
}

impl BranchRef {
    pub fn of(r: &Ref) -> Self {
        Self {
            name: r.name.clone(),
            branch: rumbo_core::branch_name(r).to_string(),
        }
    }
}

/// What is dragged: a branch of one repository view.
#[derive(Clone)]
pub struct DraggedBranch {
    pub repo: EntityId,
    pub branch: BranchRef,
    pub color: Hsla,
}

/// The chip that follows the pointer while dragging.
pub struct DragChip {
    name: String,
    color: Hsla,
}

impl Render for DragChip {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let dark = theme.is_dark();
        h_flex()
            .gap_1p5()
            .px_2()
            .py_0p5()
            .rounded_md()
            .bg(self.color)
            .shadow_md()
            .text_xs()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(on_color(dark))
            .child(
                Icon::new(icons::MERGE)
                    .size(px(12.0))
                    .text_color(on_color(dark)),
            )
            .child(self.name.clone())
    }
}

/// Text on a solid branch color.
pub fn on_color(dark: bool) -> Hsla {
    if dark {
        hsla(0., 0., 0.08, 1.)
    } else {
        white()
    }
}

/// A menu shown at a point (after a drop, or the "+N" list).
pub struct Popup {
    pub position: Point<Pixels>,
    pub menu: Entity<PopupMenu>,
    pub _sub: Subscription,
}

impl RepoView {
    /// Color of a branch label.
    fn label_color(&self, label: &RefLabel, graph: &Graph, dark: bool, muted: Hsla) -> Hsla {
        if label.kind == LabelKind::Tag {
            return muted;
        }
        let base = self
            .loaded
            .as_ref()
            .and_then(|l| l.snap.summary.base_branch.clone());
        let color = slot_color(graph.slot(Some(&label.name)), dark);
        if graph.merged.contains(&label.name) && Some(&label.name) != base.as_ref() {
            color.opacity(0.6)
        } else {
            color
        }
    }

    /// Tooltip of a label: where the branch lives.
    fn label_tip(&self, label: &RefLabel, cx: &App) -> String {
        let mut lines = vec![label.name.clone()];
        if label.kind == LabelKind::Tag {
            lines.push(t(cx, "label-tag"));
            return lines.join("\n");
        }
        if label.current {
            lines.push(t(cx, "label-current"));
        }
        if label.is_local() {
            lines.push(t(cx, "label-local"));
        }
        for (remote, _) in &label.remotes {
            let host = self
                .remotes
                .iter()
                .find(|(n, _)| n == remote)
                .map(|(_, h)| h.clone())
                .unwrap_or_default();
            let host = if host.is_empty() {
                t(cx, "remote-local-folder")
            } else {
                host
            };
            lines.push(ta(
                cx,
                "label-remote",
                [("remote", remote.clone().into()), ("host", host.into())],
            ));
        }
        if !label.is_local() {
            lines.push(t(cx, "label-remote-only"));
        }
        lines.join("\n")
    }

    /// The branch column cell of a commit row: the main label, its "+N" and
    /// a line toward the node. Returns the cell and the color of the line.
    pub(super) fn label_cell(
        &self,
        row: usize,
        commit_id: &str,
        labels: Vec<RefLabel>,
        graph: &Graph,
        cx: &mut Context<Self>,
    ) -> (AnyElement, Option<Hsla>) {
        let theme = cx.theme();
        let dark = theme.is_dark();
        let muted_fg = theme.muted_foreground;
        let (muted, border, bg) = (theme.muted, theme.border, theme.background);
        let cell = h_flex()
            .flex_none()
            .w(px(self.labels_width(cx)))
            .h_full()
            .pl_2()
            .gap_1();
        let Some(main) = labels.first().cloned() else {
            return (cell.into_any_element(), None);
        };
        let Some(loaded) = self.loaded.clone() else {
            return (cell.into_any_element(), None);
        };
        let refs = &loaded.snap.refs;
        let color = self.label_color(&main, graph, dark, muted_fg);
        let expanded = self.expanded_labels.contains(commit_id);
        let toggle = (labels.len() > 1).then(|| (commit_id.to_string(), expanded));
        let chip = self.label_chip(("label", row), &main, refs, color, true, toggle, cx);
        let rest: Vec<RefLabel> = labels[1..].to_vec();
        let more = (!rest.is_empty()).then(|| {
            let count = rest.len();
            let weak = cx.entity().downgrade();
            let current = loaded.snap.summary.current_branch.clone();
            let refs = refs.clone();
            div()
                .id(("label-more", row))
                .flex_none()
                .px_1()
                .h(px(18.0))
                .flex()
                .items_center()
                .rounded_md()
                .border_1()
                .border_color(border)
                .bg(muted)
                .text_xs()
                .text_color(muted_fg)
                .cursor_pointer()
                .hover(|s| s.border_color(muted_fg))
                .child(format!("+{count}"))
                .when(self.popup.is_none() && !cx.has_active_drag(), |d| {
                    d.tooltip({
                        let tip = rest
                            .iter()
                            .map(|l| l.name.clone())
                            .collect::<Vec<_>>()
                            .join("\n");
                        move |window, cx| Tooltip::new(tip.clone()).build(window, cx)
                    })
                })
                .on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    let (rest, refs, current) = (rest.clone(), refs.clone(), current.clone());
                    let position = window.mouse_position();
                    weak.update(cx, |this, cx| {
                        let weak = cx.entity().downgrade();
                        this.open_popup(
                            position,
                            move |mut menu, window, cx| {
                                for label in &rest {
                                    let r = refs[label.main_ref() as usize].clone();
                                    let icon = if label.kind == LabelKind::Tag {
                                        icons::TAG
                                    } else if label.is_local() {
                                        icons::LOCAL
                                    } else {
                                        icons::REMOTE
                                    };
                                    let (weak, current) = (weak.clone(), current.clone());
                                    menu = menu.submenu_with_icon(
                                        Some(Icon::new(icon)),
                                        label.name.clone(),
                                        window,
                                        cx,
                                        move |m, window, cx| {
                                            RepoView::ref_menu(
                                                weak.clone(),
                                                r.clone(),
                                                current.clone(),
                                                window,
                                                cx,
                                                m,
                                            )
                                        },
                                    );
                                }
                                menu
                            },
                            window,
                            cx,
                        );
                    })
                    .ok();
                })
        });
        let line = div()
            .flex_1()
            .min_w(px(4.0))
            .h(px(1.5))
            .bg(color.opacity(0.55));
        // The arrow inside the label shows the other labels stacked under
        // it, each in a darker shade of its own color.
        let stack = (expanded && labels.len() > 1).then(|| {
            let chips: Vec<AnyElement> = labels[1..]
                .iter()
                .enumerate()
                .map(|(i, l)| {
                    let own = self.label_color(l, graph, dark, muted_fg);
                    let deeper = hsla(own.h, own.s, own.l * 0.7, own.a);
                    self.label_chip(
                        ("label-extra", row * 64 + i),
                        l,
                        refs,
                        deeper,
                        false,
                        None,
                        cx,
                    )
                })
                .collect();
            // Drawn after the rows below, so it lies over them.
            div().absolute().top_full().left(px(8.0)).child(
                deferred(
                    v_flex()
                        .id(("label-stack", row))
                        .occlude()
                        .p_1()
                        .gap_0p5()
                        .rounded_md()
                        .border_1()
                        .border_color(border)
                        .bg(bg)
                        .shadow_md()
                        .children(chips),
                )
                .with_priority(1),
            )
        });
        (
            cell.relative()
                .child(chip)
                .children(more)
                .child(line)
                .children(stack)
                .into_any_element(),
            Some(color.opacity(0.55)),
        )
    }

    /// One label: marks, name, and (for branches) drag and drop. `toggle`
    /// (a commit id and whether its labels are open) puts the arrow that
    /// shows the commit's other labels at its end.
    #[allow(clippy::too_many_arguments)]
    fn label_chip(
        &self,
        id: impl Into<ElementId>,
        label: &RefLabel,
        refs: &[Ref],
        color: Hsla,
        shrink: bool,
        toggle: Option<(String, bool)>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let dark = cx.theme().is_dark();
        let r = refs[label.main_ref() as usize].clone();
        let solid = label.current;
        let text = if solid { on_color(dark) } else { color };
        let mark = |icon| Icon::new(icon).size(px(12.0)).text_color(text.opacity(0.9));
        let mut chip = h_flex()
            .id(id.into())
            .flex_none()
            .when(shrink, |d| d.flex_shrink(1.0).min_w_0())
            .max_w(px(self.labels_width(cx) - 40.0))
            .h(px(20.0))
            .px_1p5()
            .gap_1()
            .rounded_md()
            .border_1()
            .text_xs()
            .font_weight(FontWeight::MEDIUM)
            .cursor_pointer();
        chip = if solid {
            chip.bg(color).border_color(color)
        } else if label.kind == LabelKind::Tag {
            chip.border_color(color.opacity(0.5))
        } else if label.is_local() {
            chip.bg(color.opacity(0.13))
                .border_color(color.opacity(0.4))
        } else {
            chip.border_color(color.opacity(0.5)).border_dashed()
        };
        if label.kind == LabelKind::Tag {
            chip = chip.child(mark(icons::TAG));
        } else {
            if label.is_local() {
                chip = chip.child(mark(icons::LOCAL));
            }
            if label.is_remote() {
                chip = chip.child(mark(icons::REMOTE));
            }
        }
        let tip = self.label_tip(label, cx);
        let quiet = self.popup.is_none() && !cx.has_active_drag();
        let weak = cx.entity().downgrade();
        let current = self.current_branch();
        let menu_ref = r.clone();
        let switch_name = (label.kind == LabelKind::Branch).then(|| label.name.clone());
        let arrow = toggle.map(|(commit, open)| {
            div()
                .id("label-arrow")
                .flex_none()
                .ml(px(-2.0))
                .mr(px(-4.0))
                .size(px(16.0))
                .flex()
                .items_center()
                .justify_center()
                .rounded_sm()
                .text_color(text)
                .hover(move |s| s.bg(text.opacity(0.2)))
                .child(
                    Icon::new(if open {
                        gpui_kit::component::IconName::ChevronUp
                    } else {
                        gpui_kit::component::IconName::ChevronDown
                    })
                    .size(px(12.0)),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    if !this.expanded_labels.remove(&commit) {
                        this.expanded_labels.insert(commit.clone());
                    }
                    cx.notify();
                }))
        });
        let chip = chip
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_color(text)
                    .child(label.name.clone()),
            )
            .children(arrow)
            // No tooltip over a menu or while dragging: it would cover them.
            .when(quiet, |d| {
                d.tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
            })
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                if event.click_count() >= 2
                    && let Some(name) = switch_name.clone()
                {
                    cx.stop_propagation();
                    this.switch_to(name, window, cx);
                }
            }));
        let chip = if label.kind == LabelKind::Tag || r.kind == RefKind::Tag {
            chip
        } else {
            self.branch_dnd(chip, BranchRef::of(&r), color, cx)
        };
        chip.context_menu(move |menu, window, cx| {
            RepoView::ref_menu(
                weak.clone(),
                menu_ref.clone(),
                current.clone(),
                window,
                cx,
                menu,
            )
        })
        .into_any_element()
    }

    /// Makes `el` draggable as `branch` and a drop target for other
    /// branches.
    pub(super) fn branch_dnd(
        &self,
        el: Stateful<Div>,
        branch: BranchRef,
        color: Hsla,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let repo = cx.entity_id();
        let dragged = DraggedBranch {
            repo,
            branch: branch.clone(),
            color,
        };
        let mine = branch.branch.clone();
        let mine_drop = mine.clone();
        let target = branch.clone();
        el.on_drag(dragged, |d, _, _, cx| {
            cx.new(|_| DragChip {
                name: d.branch.name.clone(),
                color: d.color,
            })
        })
        .can_drop(move |any, _, _| {
            any.downcast_ref::<DraggedBranch>()
                .is_some_and(|d| d.repo == repo && d.branch.branch != mine)
        })
        .drag_over::<DraggedBranch>(move |style, _, _, _| {
            style.bg(color.opacity(0.28)).border_color(color).border_2()
        })
        .on_drop(cx.listener(move |this, d: &DraggedBranch, window, cx| {
            if d.repo != repo || d.branch.branch == mine_drop {
                return;
            }
            this.drop_on_branch(d.branch.clone(), target.clone(), window, cx);
        }))
    }

    /// A branch dropped on another one: merge, rebase or compare.
    fn drop_on_branch(
        &mut self,
        dragged: BranchRef,
        target: BranchRef,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let position = window.mouse_position();
        let current = self.current_branch();
        let refs = self.refs();
        let weak = cx.entity().downgrade();
        let into_target = on_branch_name(&refs, &target.name);
        let move_dragged = on_branch_name(&refs, &dragged.name);
        let merge_switch = current.as_deref() != Some(into_target.as_str());
        let rebase_switch = current.as_deref() != Some(move_dragged.as_str());
        let (x, y) = (dragged.name.clone(), target.name.clone());
        let merge_label = ta(
            cx,
            if merge_switch {
                "dnd-merge-switch"
            } else {
                "dnd-merge"
            },
            [
                ("name", x.clone().into()),
                ("target", into_target.clone().into()),
            ],
        );
        let rebase_label = ta(
            cx,
            if rebase_switch {
                "dnd-rebase-switch"
            } else {
                "dnd-rebase"
            },
            [
                ("name", move_dragged.clone().into()),
                ("target", y.clone().into()),
            ],
        );
        let compare_label = ta(
            cx,
            "dnd-compare",
            [("name", x.clone().into()), ("target", y.clone().into())],
        );
        self.open_popup(
            position,
            move |menu, _, _| {
                let (w1, w2, w3) = (weak.clone(), weak.clone(), weak.clone());
                let (x1, t1) = (x.clone(), into_target.clone());
                let (y2, d2) = (y.clone(), move_dragged.clone());
                let (x3, y3) = (x.clone(), y.clone());
                menu.item(
                    PopupMenuItem::new(merge_label.clone())
                        .icon(Icon::new(icons::MERGE))
                        .on_click(move |_, window, cx| {
                            let (x, t) = (x1.clone(), t1.clone());
                            w1.update(cx, |this, cx| this.ask_integrate(x, t, false, window, cx))
                                .ok();
                        }),
                )
                .item(
                    PopupMenuItem::new(rebase_label.clone())
                        .icon(Icon::new(gpui_kit::component::IconName::Redo2))
                        .on_click(move |_, window, cx| {
                            let (y, d) = (y2.clone(), d2.clone());
                            w2.update(cx, |this, cx| this.ask_integrate(y, d, true, window, cx))
                                .ok();
                        }),
                )
                .separator()
                .item(
                    PopupMenuItem::new(compare_label.clone())
                        .icon(Icon::new(icons::COMPARE))
                        .on_click(move |_, _, cx| {
                            let (x, y) = (x3.clone(), y3.clone());
                            w3.update(cx, |this, cx| this.compare_pair(x, Some(y), cx))
                                .ok();
                        }),
                )
            },
            window,
            cx,
        );
    }

    /// Makes the pull request section header a drop target: "Create a pull
    /// request from X".
    pub(super) fn pr_drop(&self, el: Stateful<Div>, cx: &mut Context<Self>) -> Stateful<Div> {
        let repo = cx.entity_id();
        let accent = crate::theme::base_blue(cx.theme().is_dark());
        el.can_drop(move |any, _, _| {
            any.downcast_ref::<DraggedBranch>()
                .is_some_and(|d| d.repo == repo)
        })
        .drag_over::<DraggedBranch>(move |style, _, _, _| {
            style
                .bg(accent.opacity(0.18))
                .border_1()
                .border_color(accent)
        })
        .on_drop(cx.listener(move |this, d: &DraggedBranch, window, cx| {
            if d.repo != repo {
                return;
            }
            let position = window.mouse_position();
            let branch = on_branch_name(&this.refs(), &d.branch.name);
            let label = ta(cx, "dnd-create-pr", [("name", branch.clone().into())]);
            let weak = cx.entity().downgrade();
            this.open_popup(
                position,
                move |menu, _, _| {
                    let (weak, branch) = (weak.clone(), branch.clone());
                    menu.item(
                        PopupMenuItem::new(label.clone())
                            .icon(Icon::new(icons::PULL_REQUEST))
                            .on_click(move |_, window, cx| {
                                let branch = branch.clone();
                                weak.update(cx, |this, cx| this.pr_from(branch, window, cx))
                                    .ok();
                            }),
                    )
                },
                window,
                cx,
            );
        }))
    }

    /// Creates a pull request from `branch`, switching to it first (after
    /// asking) when it is not the current one.
    fn pr_from(&mut self, branch: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.current_branch().as_deref() == Some(branch.as_str()) {
            return self.create_pr_for(branch, window, cx);
        }
        let weak = cx.entity().downgrade();
        confirm(
            window,
            ta(cx, "dnd-create-pr", [("name", branch.clone().into())]),
            ta(cx, "dnd-pr-switch-body", [("name", branch.clone().into())]),
            t(cx, "dnd-switch-and-continue"),
            false,
            cx,
            move |window, cx| {
                let branch = branch.clone();
                weak.update(cx, |this, cx| {
                    let b = branch.clone();
                    let then: AfterPush =
                        Box::new(move |this, window, cx| this.create_pr_for(b, window, cx));
                    this.switch_then(branch, Some(then), window, cx)
                })
                .ok();
            },
        );
    }

    /// Shows a menu at `position` until a choice or a click elsewhere.
    pub(super) fn open_popup(
        &mut self,
        position: Point<Pixels>,
        build: impl FnOnce(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let focus = self.focus.clone();
        let menu = PopupMenu::build(window, cx, move |menu, window, cx| {
            build(menu.action_context(focus), window, cx)
        });
        menu.focus_handle(cx).focus(window, cx);
        let sub = cx.subscribe_in(&menu, window, |this, _, _: &DismissEvent, window, cx| {
            this.popup = None;
            window.focus(&this.focus, cx);
            cx.notify();
        });
        self.popup = Some(Popup {
            position,
            menu,
            _sub: sub,
        });
        cx.notify();
    }

    /// The open popup menu, drawn over everything.
    pub(super) fn render_popup(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let popup = self.popup.as_ref()?;
        Some(
            deferred(
                div()
                    .id("popup-backdrop")
                    .absolute()
                    .inset_0()
                    .occlude()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, window, cx| {
                            this.popup = None;
                            window.focus(&this.focus, cx);
                            cx.notify();
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|this, _, _, cx| {
                            this.popup = None;
                            cx.notify();
                        }),
                    )
                    .child(
                        anchored()
                            .position(popup.position)
                            .snap_to_window_with_margin(px(8.))
                            .child(popup.menu.clone()),
                    ),
            )
            .with_priority(2)
            .into_any_element(),
        )
    }
}
