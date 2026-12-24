//! The repository's action bar, under the title bar: where the
//! repository lives, open in an editor or a terminal and what is running on
//! the left, fetch, pull, push, "create branch", stash
//! and pop centered, and the commit search on the right.

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Input;
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, IconName, Sizable as _, h_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use rumbo_core::sync::PullMode;

use super::RepoView;
use crate::actions::{Fetch, NewBranch, PopStash, Pull, Push, SaveStash};
use crate::open_in;
use crate::state::{t, ta};
use crate::theme::base_blue;

/// Below this window width the buttons show their icon only.
const NARROW: f32 = 980.0;

impl RepoView {
    pub(super) fn render_toolbar(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let dark = theme.is_dark();
        let (muted_fg, border, bar) = (theme.muted_foreground, theme.border, theme.background);
        let narrow = window.viewport_size().width < px(NARROW);
        let summary = self.summary();
        let (unpushed, unpulled) = summary.map_or((None, None), |s| (s.unpushed, s.unpulled));
        let busy = self.busy_status();
        let is_busy = busy.is_some();

        let button = |id: &'static str,
                      label: String,
                      icon: Icon,
                      count: Option<usize>,
                      tip: String,
                      action: &dyn Action,
                      run: fn(&mut RepoView, &mut Window, &mut Context<RepoView>),
                      cx: &mut Context<Self>| {
            let label = match count.filter(|c| *c > 0) {
                Some(c) if narrow => c.to_string(),
                Some(c) => format!("{label} {c}"),
                None if narrow => String::new(),
                None => label,
            };
            Button::new(id)
                .ghost()
                .icon(icon)
                .when(!label.is_empty(), |b| b.label(label))
                .tooltip_with_action(tip, action, Some("RepoView"))
                .disabled(is_busy)
                .on_click(cx.listener(move |this, _, window, cx| run(this, window, cx)))
        };
        let fetch = button(
            "fetch",
            t(cx, "fetch"),
            Icon::new(IconName::RefreshCw),
            None,
            t(cx, "fetch-tip"),
            &Fetch,
            |r, w, cx| r.fetch(w, cx),
            cx,
        );
        let pull = button(
            "pull",
            t(cx, "pull"),
            Icon::new(IconName::ArrowDown),
            unpulled,
            t(cx, "pull-tip"),
            &Pull,
            |r, w, cx| r.pull(PullMode::Default, w, cx),
            cx,
        );
        let push = button(
            "push",
            t(cx, "push"),
            Icon::new(IconName::ArrowUp),
            unpushed,
            t(cx, "push-tip"),
            &Push,
            |r, w, cx| r.push(w, cx),
            cx,
        );
        let new_branch = button(
            "new-branch",
            t(cx, "toolbar-new-branch"),
            Icon::new(crate::icons::NEW_BRANCH),
            None,
            t(cx, "toolbar-new-branch-tip"),
            &NewBranch,
            |r, w, cx| {
                let start = r.selected_start();
                r.new_branch(start, w, cx)
            },
            cx,
        );

        let stash = button(
            "stash",
            t(cx, "toolbar-stash"),
            Icon::new(crate::icons::STASH),
            None,
            t(cx, "toolbar-stash-tip"),
            &SaveStash,
            |r, w, cx| r.save_stash(w, cx),
            cx,
        )
        .disabled(is_busy || self.changes.is_empty());
        let latest = self.stashes.first().cloned();
        let pop_tip = match &latest {
            Some(s) => ta(
                cx,
                "toolbar-pop-tip",
                [("message", s.message.clone().into())],
            ),
            None => t(cx, "toolbar-pop-none"),
        };
        let pop = button(
            "pop",
            t(cx, "toolbar-pop"),
            Icon::new(crate::icons::POP),
            Some(self.stashes.len()),
            pop_tip,
            &PopStash,
            |r, w, cx| r.pop_latest_stash(w, cx),
            cx,
        )
        .disabled(is_busy || latest.is_none());

        // Left and right sides share the free width equally, so the buttons
        // stay centered in the window.
        let left = h_flex()
            .flex_1()
            .min_w_0()
            .gap_2()
            .text_xs()
            .text_color(muted_fg)
            .child(
                h_flex()
                    .flex_none()
                    .children(self.home.as_ref().map(|home| {
                        open_in::home("repo-home", home, self.owner_picture.clone(), cx)
                    }))
                    .children(self.render_account_menu(is_busy, cx)),
            )
            .child(
                h_flex()
                    .flex_none()
                    .gap_1()
                    .child(
                        h_flex()
                            .child(open_in::editor("open-editor", &self.path, cx).ghost())
                            .children(open_in::editor_menu(
                                "choose-editor",
                                &self.path,
                                |b| b.xsmall().ghost(),
                                cx,
                            )),
                    )
                    .child(
                        open_in::terminal("open-terminal", &self.path, t(cx, "open-terminal-repo"))
                            .ghost(),
                    ),
            )
            .children(self.render_branch_task(cx))
            .when_some(busy, |d, (label, progress)| {
                d.child(
                    h_flex()
                        .min_w_0()
                        .gap_1p5()
                        .child(Spinner::new().xsmall().color(base_blue(dark)))
                        .child(div().flex_none().child(label))
                        .child(div().min_w_0().truncate().child(progress)),
                )
            });
        let center = h_flex()
            .flex_none()
            .gap_1()
            .child(fetch)
            .child(pull)
            .child(push)
            .child(div().w(px(1.0)).h(px(20.0)).mx_1().bg(border))
            .child(new_branch)
            .child(div().w(px(1.0)).h(px(20.0)).mx_1().bg(border))
            .child(stash)
            .child(pop);

        h_flex()
            .id("repo-toolbar")
            .flex_none()
            .h(px(42.0))
            .px_3()
            .gap_3()
            .bg(crate::glass::surface(bar, cx))
            .border_b_1()
            .border_color(border)
            .child(left)
            .child(center)
            .child(
                h_flex().flex_1().min_w_0().justify_end().child(
                    div()
                        .w(px(if narrow { 180.0 } else { 260.0 }))
                        .min_w_0()
                        .child(
                            Input::new(&self.search)
                                .small()
                                .prefix(Icon::new(IconName::Search).xsmall().text_color(muted_fg))
                                .cleanable(true),
                        ),
                ),
            )
            .into_any_element()
    }
}
