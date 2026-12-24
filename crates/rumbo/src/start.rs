//! Start screen: projects and recent repositories.

use std::collections::HashMap;
use std::path::PathBuf;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme as _, Icon, IconName, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use rumbo_core::RepoSummary;

use crate::state::{display_path, i18n, settings, t, ta};
use crate::theme::{base_blue, pending};

pub enum StartEvent {
    PickFolder,
    Clone,
    Create,
    OpenPath(PathBuf),
    OpenProject(usize),
}

pub struct StartView {
    summaries: HashMap<PathBuf, Option<RepoSummary>>,
    /// A message for the person, e.g. a folder without repositories.
    pub notice: Option<String>,
}

impl EventEmitter<StartEvent> for StartView {}

impl StartView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            summaries: HashMap::new(),
            notice: None,
        };
        this.refresh(cx);
        this
    }

    /// Reads the status of the recent repositories again.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        for path in settings(cx).recent_repos.clone() {
            cx.spawn(async move |this, cx| {
                let p = path.clone();
                let summary = cx
                    .background_executor()
                    .spawn(async move { rumbo_core::read::summary(&p).ok() })
                    .await;
                this.update(cx, |this, cx| {
                    this.summaries.insert(path, summary);
                    cx.notify();
                })
                .ok();
            })
            .detach();
        }
    }
}

impl Render for StartView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let dark = theme.is_dark();
        let (bg, fg, muted_fg, border, hover, card) = (
            theme.background,
            theme.foreground,
            theme.muted_foreground,
            theme.border,
            theme.list_hover,
            theme.sidebar,
        );
        let strings = i18n(cx);
        let prefs = settings(cx).clone();

        let heading = |text: String| {
            div()
                .pt_6()
                .pb_2()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(muted_fg)
                .child(text.to_uppercase())
        };
        let list = || {
            v_flex()
                .rounded_lg()
                .border_1()
                .border_color(border)
                .bg(crate::glass::reading(card, cx))
                .overflow_hidden()
        };

        let projects: Vec<AnyElement> =
            prefs
                .projects_by_recency()
                .into_iter()
                .map(|i| {
                    let p = &prefs.projects[i];
                    let names: Vec<String> = p
                        .repos
                        .iter()
                        .filter_map(|r| r.file_name().map(|n| n.to_string_lossy().into_owned()))
                        .collect();
                    h_flex()
                        .id(("project", i))
                        .px_4()
                        .py_2p5()
                        .gap_3()
                        .border_b_1()
                        .border_color(border.opacity(0.6))
                        .cursor_pointer()
                        .hover(move |s| s.bg(hover))
                        .on_click(
                            cx.listener(move |_, _, _, cx| cx.emit(StartEvent::OpenProject(i))),
                        )
                        .child(
                            Icon::new(IconName::FolderOpen)
                                .small()
                                .text_color(base_blue(dark)),
                        )
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .child(
                                    div()
                                        .text_sm()
                                        .font_weight(FontWeight::MEDIUM)
                                        .child(p.name.clone()),
                                )
                                .child(div().text_xs().text_color(muted_fg).truncate().child(
                                    format!(
                                        "{} · {}",
                                        ta(
                                            cx,
                                            "project-repo-count",
                                            [("count", p.repos.len().into())]
                                        ),
                                        names.join(", ")
                                    ),
                                )),
                        )
                        .child(div().flex_none().text_xs().text_color(muted_fg).child(ta(
                            cx,
                            "opened-ago",
                            [("when", strings.ago(p.last_opened).into())],
                        )))
                        .into_any_element()
                })
                .collect();

        let recent: Vec<AnyElement> = prefs
            .recent_repos
            .iter()
            .enumerate()
            .map(|(i, path)| {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.display().to_string());
                let summary = self.summaries.get(path).cloned().flatten();
                let open = path.clone();
                h_flex()
                    .id(("recent", i))
                    .px_4()
                    .py_2p5()
                    .gap_3()
                    .border_b_1()
                    .border_color(border.opacity(0.6))
                    .cursor_pointer()
                    .hover(move |s| s.bg(hover))
                    .on_click(
                        cx.listener(move |_, _, _, cx| cx.emit(StartEvent::OpenPath(open.clone()))),
                    )
                    .child(Icon::new(IconName::Folder).small().text_color(muted_fg))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(div().text_sm().font_weight(FontWeight::MEDIUM).child(name))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(muted_fg)
                                    .truncate()
                                    .child(display_path(path)),
                            ),
                    )
                    .when_some(summary, |d, s| {
                        d.child(
                            div()
                                .flex_none()
                                .text_xs()
                                .px_2()
                                .py_0p5()
                                .rounded_md()
                                .bg(theme.muted)
                                .child(
                                    s.current_branch
                                        .clone()
                                        .unwrap_or_else(|| t(cx, "detached")),
                                ),
                        )
                        .child(
                            div()
                                .flex_none()
                                .w(px(130.0))
                                .text_right()
                                .text_xs()
                                .when(s.changed_files > 0, |d| d.text_color(pending(dark)))
                                .when(s.changed_files == 0, |d| d.text_color(muted_fg))
                                .child(match s.changed_files {
                                    0 => t(cx, "status-no-changes"),
                                    n => ta(cx, "status-changed-files", [("count", n.into())]),
                                }),
                        )
                    })
                    .into_any_element()
            })
            .collect();

        let empty = projects.is_empty() && recent.is_empty();
        v_flex()
            .id("start")
            .size_full()
            .bg(crate::glass::surface(bg, cx))
            .text_color(fg)
            .overflow_y_scroll()
            .items_center()
            .child(
                v_flex()
                    .w_full()
                    .max_w(px(760.0))
                    .px_6()
                    .pt_10()
                    .pb_8()
                    .child(
                        h_flex()
                            .gap_3()
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .child(
                                        h_flex()
                                            .gap_2()
                                            .child(
                                                img(crate::icons::APP_ICON_MEDIUM)
                                                    .size(px(28.0))
                                                    .flex_none(),
                                            )
                                            .child(
                                                div()
                                                    .text_2xl()
                                                    .font_weight(FontWeight::BOLD)
                                                    .child("Rumbo"),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .pt_1()
                                            .text_sm()
                                            .text_color(muted_fg)
                                            .child(t(cx, "start-tagline")),
                                    ),
                            )
                            .child(
                                Button::new("start-open")
                                    .primary()
                                    .small()
                                    .icon(IconName::FolderOpen)
                                    .label(t(cx, "start-open"))
                                    .on_click(
                                        cx.listener(|_, _, _, cx| cx.emit(StartEvent::PickFolder)),
                                    ),
                            )
                            .child(
                                Button::new("start-clone")
                                    .small()
                                    .outline()
                                    .icon(crate::icons::CLONE)
                                    .label(t(cx, "start-clone"))
                                    .on_click(
                                        cx.listener(|_, _, _, cx| cx.emit(StartEvent::Clone)),
                                    ),
                            )
                            .child(
                                Button::new("start-create")
                                    .small()
                                    .outline()
                                    .icon(crate::icons::NEW_REPO)
                                    .label(t(cx, "start-create"))
                                    .on_click(
                                        cx.listener(|_, _, _, cx| cx.emit(StartEvent::Create)),
                                    ),
                            ),
                    )
                    .when_some(self.notice.clone(), |d, notice| {
                        d.child(
                            div()
                                .mt_4()
                                .px_3()
                                .py_2()
                                .rounded_md()
                                .bg(theme.danger.opacity(0.1))
                                .text_sm()
                                .text_color(theme.danger)
                                .child(notice),
                        )
                    })
                    .when(empty, |d| {
                        d.child(
                            div()
                                .mt_8()
                                .p_6()
                                .rounded_lg()
                                .border_1()
                                .border_dashed()
                                .border_color(border)
                                .text_sm()
                                .text_color(muted_fg)
                                .child(t(cx, "start-empty")),
                        )
                    })
                    .when(!projects.is_empty(), |d| {
                        d.child(heading(t(cx, "start-projects")))
                            .child(list().children(projects))
                    })
                    .when(!recent.is_empty(), |d| {
                        d.child(heading(t(cx, "start-recent")))
                            .child(list().children(recent))
                    }),
            )
    }
}
