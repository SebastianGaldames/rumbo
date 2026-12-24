//! A section of the left column in full, as a table in the middle instead
//! of the graph: every branch, pull request, stash, tag or run (the cards
//! have their board). Its rows do what the section's do: a click shows it in the right panel, and
//! the right button opens the same menu.

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::rc::Rc;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Input;
use gpui_kit::component::menu::ContextMenuExt as _;
use gpui_kit::component::{
    ActiveTheme as _, Icon, IconName, Selectable as _, Sizable as _, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use rumbo_core::forge::{PullRequest, Run};
use rumbo_core::stash::Stash;
use rumbo_core::{Commit, Ref, RefKind, RepoSnapshot, branch_name};
use rumbo_graph::branch_of;

use super::pr_ops::PrStatus;
use super::{RepoView, Right, Section, Sel};
use crate::pr_panel::{checks_look, state_look};
use crate::run_panel::{run_look, took};
use crate::smooth::SmoothScroll as _;
use crate::state::{i18n, t, ta};
use crate::theme::slot_color;

const ROW: f32 = 34.0;

/// A column: the message id of its title, its share of the width, and the
/// least width of the table that shows it (with the right panel open there
/// is not room for all).
type Column = (&'static str, f32, f32);

const BRANCHES: &[Column] = &[
    ("table-branch", 32.0, 0.0),
    ("table-where", 16.0, 640.0),
    ("table-last-commit", 23.0, 460.0),
    ("table-author", 13.0, 560.0),
    ("table-date", 16.0, 0.0),
];
const PULLS: &[Column] = &[
    ("table-title", 30.0, 0.0),
    ("table-author", 12.0, 560.0),
    ("table-into", 18.0, 640.0),
    ("table-state", 10.0, 0.0),
    ("table-checks", 17.0, 460.0),
    ("table-updated", 13.0, 460.0),
];
const STASHES: &[Column] = &[
    ("table-message", 60.0, 0.0),
    ("table-branch", 24.0, 460.0),
    ("table-date", 16.0, 0.0),
];
const TAGS: &[Column] = &[
    ("table-tag", 21.0, 0.0),
    ("table-commit", 11.0, 560.0),
    ("table-message", 41.0, 0.0),
    ("table-author", 14.0, 560.0),
    ("table-date", 13.0, 460.0),
];
const RUNS: &[Column] = &[
    ("table-workflow", 17.0, 560.0),
    ("table-title", 27.0, 0.0),
    ("table-branch", 17.0, 460.0),
    ("table-state", 13.0, 0.0),
    ("table-took", 13.0, 640.0),
    ("table-date", 13.0, 460.0),
];

/// Each column's part of a table this wide, from 0 to 1; `None` for those
/// it has no room for.
fn parts(columns: &[Column], width: f32) -> Vec<Option<f32>> {
    let shows = |c: &Column| width >= c.2;
    let total: f32 = columns.iter().filter(|c| shows(c)).map(|c| c.1).sum();
    columns
        .iter()
        .map(|c| shows(c).then_some(c.1 / total))
        .collect()
}

/// Where the commits of the branches and tags are in the snapshot.
pub(super) fn tips(snap: &RepoSnapshot) -> HashMap<String, u32> {
    let mut wanted: HashSet<&str> = snap.refs.iter().map(|r| r.target.as_str()).collect();
    let mut tips = HashMap::with_capacity(wanted.len());
    for (i, c) in snap.commits.iter().enumerate() {
        if wanted.is_empty() {
            break;
        }
        if wanted.remove(c.id.as_str()) {
            tips.insert(c.id.clone(), i as u32);
        }
    }
    tips
}

/// What the rows are made from.
#[derive(Clone)]
enum Rows {
    /// Branches or tags, and the local branches that are on a remote too.
    Refs(Rc<Vec<Ref>>, Rc<HashSet<String>>),
    Pulls(Rc<Vec<PullRequest>>),
    Stashes(Rc<Vec<Stash>>),
    Runs(Rc<Vec<Run>>),
}

impl Rows {
    fn len(&self) -> usize {
        match self {
            Self::Refs(l, _) => l.len(),
            Self::Pulls(l) => l.len(),
            Self::Stashes(l) => l.len(),
            Self::Runs(l) => l.len(),
        }
    }
}

/// Those of `list` with `query` in one of their texts.
fn matching<T: Clone>(list: &[T], query: &str, texts: impl Fn(&T) -> String) -> Rc<Vec<T>> {
    Rc::new(
        list.iter()
            .filter(|x| query.is_empty() || texts(x).to_lowercase().contains(query))
            .cloned()
            .collect(),
    )
}

pub(super) fn section_title(section: Section) -> &'static str {
    match section {
        Section::Changes => "section-changes",
        Section::Branches => "section-branches",
        Section::PullRequests => "section-prs",
        Section::Stash => "section-stash",
        Section::Tags => "section-tags",
        Section::Tasks => "section-tasks",
        Section::Actions => "section-runs",
    }
}

fn columns(section: Section) -> &'static [Column] {
    match section {
        Section::Changes | Section::Tasks => &[],
        Section::Branches => BRANCHES,
        Section::PullRequests => PULLS,
        Section::Stash => STASHES,
        Section::Tags => TAGS,
        Section::Actions => RUNS,
    }
}

/// Text cut with "…" when it does not fit.
fn text(text: impl Into<SharedString>) -> Div {
    div().min_w_0().truncate().child(text.into())
}

/// A mark (a dot, an icon) and a text.
fn marked(mark: impl IntoElement, label: Div) -> Div {
    h_flex()
        .min_w_0()
        .gap_2()
        .child(div().flex_none().child(mark))
        .child(label)
}

fn dot(color: Hsla) -> Div {
    div().size(px(8.0)).rounded_full().bg(color)
}

impl RepoView {
    /// Someone sees what the section has, in the column or as a table.
    pub(super) fn section_seen(&self, section: Section, cx: &App) -> bool {
        (self.open[section as usize] && !self.left_folded(cx)) || self.table == Some(section)
    }

    /// Shows the section as a table, or the graph again when it was.
    fn toggle_table(&mut self, section: Section, window: &mut Window, cx: &mut Context<Self>) {
        if self.table == Some(section) {
            return self.close_table(window, cx);
        }
        self.open_table(section, window, cx);
    }

    pub(super) fn open_table(
        &mut self,
        section: Section,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.table = Some(section);
        self.table_scroll = UniformListScrollHandle::new();
        self.table_filter
            .update(cx, |s, cx| s.set_value("", window, cx));
        match section {
            Section::PullRequests => self.ensure_prs(cx),
            Section::Actions => self.ensure_runs(cx),
            _ => {}
        }
        // Esc closes it.
        window.focus(&self.focus, cx);
        cx.notify();
    }

    pub(super) fn close_table(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.table = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// The button of a section's header that shows it as a table.
    pub(super) fn table_button(&self, section: Section, cx: &mut Context<Self>) -> Button {
        Button::new(("section-table", section as usize))
            .ghost()
            .xsmall()
            .icon(crate::icons::TABLE)
            .selected(self.table == Some(section))
            .tooltip(t(cx, "table-show"))
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.toggle_table(section, window, cx)
            }))
    }

    fn commit_at(&self, r: &Ref) -> Option<&Commit> {
        let loaded = self.loaded.as_ref()?;
        let i = *loaded.tips.get(&r.target)?;
        loaded.snap.commits.get(i as usize)
    }

    /// What the table lists, already filtered; `None` when there is
    /// nothing to list (not read yet, failed, empty).
    fn table_rows(&self, section: Section, cx: &App) -> Option<Rows> {
        let query = self.table_filter.read(cx).value().trim().to_lowercase();
        let of_ref = |r: &Ref| {
            let commit = self.commit_at(r);
            let (subject, author) = commit.map_or(("", ""), |c| (&c.subject, &c.author));
            format!("{}\n{subject}\n{author}", r.name)
        };
        let rows = match section {
            Section::Changes | Section::Tasks => return None,
            Section::Branches | Section::Tags => {
                let loaded = self.loaded.as_ref()?;
                let refs = &loaded.snap.refs;
                let list: Vec<Ref> = if section == Section::Tags {
                    let tags = refs.iter().filter(|r| r.kind == RefKind::Tag);
                    tags.rev().cloned().collect()
                } else {
                    loaded.recent.iter().map(|&i| refs[i].clone()).collect()
                };
                if list.is_empty() {
                    return None;
                }
                let on_remote = refs
                    .iter()
                    .filter(|r| r.kind == RefKind::Remote)
                    .filter_map(|r| branch_of(r).map(str::to_string))
                    .collect();
                Rows::Refs(matching(&list, &query, of_ref), Rc::new(on_remote))
            }
            Section::PullRequests => match &self.prs.status {
                PrStatus::Ready(l) if !l.is_empty() => Rows::Pulls(matching(l, &query, |p| {
                    format!(
                        "#{} {}\n{}\n{}\n{}",
                        p.number, p.title, p.author, p.head, p.base
                    )
                })),
                _ => return None,
            },
            Section::Stash => {
                if self.stashes.is_empty() {
                    return None;
                }
                Rows::Stashes(matching(&self.stashes, &query, |s| {
                    format!("{}\n{}", s.message, s.branch.as_deref().unwrap_or_default())
                }))
            }
            Section::Actions => {
                let shown = self.runs.shown().filter(|l| !l.is_empty())?;
                Rows::Runs(matching(&shown, &query, |r| {
                    format!("{}\n{}\n{}", r.workflow, r.title, r.branch)
                }))
            }
        };
        Some(rows)
    }

    pub(super) fn render_table(&mut self, section: Section, cx: &mut Context<Self>) -> AnyElement {
        let rows = self.table_rows(section, cx);
        let theme = cx.theme();
        let (muted_fg, border) = (theme.muted_foreground, theme.border);
        let count = rows.as_ref().map(Rows::len);
        let head = h_flex()
            .flex_none()
            .h(px(44.0))
            .px_4()
            .gap_2()
            .border_b_1()
            .border_color(border)
            .child(
                div()
                    .flex_none()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(t(cx, section_title(section))),
            )
            .children(count.map(|c| {
                div()
                    .flex_none()
                    .text_xs()
                    .text_color(muted_fg)
                    .child(c.to_string())
            }))
            .child(div().flex_1())
            .child(
                div().w(px(220.0)).min_w_0().child(
                    Input::new(&self.table_filter)
                        .small()
                        .prefix(Icon::new(IconName::Search).xsmall().text_color(muted_fg)),
                ),
            )
            .children(self.section_buttons(section, cx))
            .child(
                Button::new("table-close")
                    .ghost()
                    .xsmall()
                    .icon(IconName::Close)
                    .tooltip(t(cx, "table-close"))
                    .on_click(cx.listener(|this, _, window, cx| this.close_table(window, cx))),
            );
        let table = v_flex()
            .id("section-table")
            .relative()
            .size_full()
            .child(self.measure_table(cx))
            .child(head);
        let Some(rows) = rows else {
            // What the section says in the column: loading, a problem,
            // nothing yet.
            let body = match section {
                Section::PullRequests => self.render_prs(cx),
                Section::Actions => self.render_runs(cx),
                _ if self.loaded.is_none() => vec![crate::skeletons::list(8)],
                _ => {
                    let id = match section {
                        Section::Stash => "stash-empty",
                        Section::Tags => "no-tags",
                        _ => "no-commits",
                    };
                    let note = div().px_4().text_sm().text_color(muted_fg);
                    vec![note.child(t(cx, id)).into_any_element()]
                }
            };
            return table
                .child(v_flex().py_3().max_w(px(560.0)).children(body))
                .into_any_element();
        };
        let filters = match section {
            Section::PullRequests => self.pr_filters(cx),
            Section::Actions => Some(self.run_filters(cx)),
            _ => None,
        };
        let titles = h_flex()
            .flex_none()
            .h(px(30.0))
            .px_4()
            .border_b_1()
            .border_color(border)
            .text_xs()
            .font_weight(FontWeight::MEDIUM)
            .text_color(muted_fg)
            .children(
                columns(section)
                    .iter()
                    .zip(parts(columns(section), self.table_width))
                    .filter_map(|(column, part)| {
                        let title = text(t(cx, column.0));
                        Some(div().w(relative(part?)).min_w_0().pr_3().child(title))
                    }),
            );
        let total = rows.len();
        let list = uniform_list(
            "section-table-rows",
            total,
            cx.processor(move |this, range: Range<usize>, _, cx| {
                range
                    .filter_map(|i| this.table_row(section, &rows, i, cx))
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.table_scroll)
        .size_full()
        .pb_2();
        table
            .children(filters.map(|f| div().flex_none().pt_2().child(f)))
            .child(titles)
            .when(total == 0, |d| {
                d.child(
                    div()
                        .p_4()
                        .text_sm()
                        .text_color(muted_fg)
                        .child(t(cx, "table-no-match")),
                )
            })
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(list)
                    .smooth_scrollbar(&self.table_scroll),
            )
            .into_any_element()
    }

    /// How wide the table is, is known after layout: looked at then, and
    /// drawn again only when it changed.
    fn measure_table(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let known = self.table_width;
        let weak = cx.entity().downgrade();
        canvas(
            move |bounds, window, _| {
                let width = bounds.size.width.as_f32();
                if width != known {
                    window.on_next_frame(move |_, cx| {
                        weak.update(cx, |this, cx| {
                            this.table_width = width;
                            cx.notify();
                        })
                        .ok();
                    });
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full()
    }

    fn table_row(
        &self,
        section: Section,
        rows: &Rows,
        i: usize,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let theme = cx.theme();
        let (hover, active, border) = (theme.list_hover, theme.list_active, theme.border);
        let row = |cells: Vec<Div>, selected: bool| {
            let parts = parts(columns(section), self.table_width);
            h_flex()
                .id(("table-row", i))
                .w_full()
                .h(px(ROW))
                .px_4()
                .text_sm()
                .border_b_1()
                .border_color(border.opacity(0.5))
                .cursor_pointer()
                .when(selected, |d| d.bg(active))
                .hover(move |s| s.bg(hover))
                .children(parts.into_iter().zip(cells).filter_map(|(part, cell)| {
                    Some(div().w(relative(part?)).min_w_0().pr_3().child(cell))
                }))
        };
        let weak = cx.entity().downgrade();
        Some(match rows {
            Rows::Refs(list, on_remote) => {
                let r = list.get(i)?.clone();
                let cells = self.ref_cells(section, &r, on_remote, cx);
                let selected = match (&self.selected, &self.loaded) {
                    (Some(Sel::Commit(c)), Some(l)) => l.tips.get(&r.target) == Some(c),
                    _ => false,
                };
                let switch = (r.kind != RefKind::Tag).then(|| branch_name(&r).to_string());
                let target = r.target.clone();
                let current = self.current_branch();
                row(cells, selected)
                    .on_click(cx.listener(move |this, e: &ClickEvent, window, cx| {
                        // As in the column: double click switches to it.
                        match &switch {
                            Some(name) if e.click_count() >= 2 => {
                                this.switch_to(name.clone(), window, cx)
                            }
                            _ => this.select_commit_id(&target, false, cx),
                        }
                    }))
                    .context_menu(move |menu, window, cx| {
                        let (weak, current) = (weak.clone(), current.clone());
                        Self::ref_menu(weak, r.clone(), current, window, cx, menu)
                    })
                    .into_any_element()
            }
            Rows::Pulls(list) => {
                let pr = list.get(i)?.clone();
                let selected = self.prs.selected == Some(pr.number)
                    && self.panel_open
                    && self.right == Right::PullRequest;
                row(pull_cells(&pr, cx), selected)
                    .on_click(
                        cx.listener(move |this, _, window, cx| {
                            this.click_pr(pr.clone(), window, cx)
                        }),
                    )
                    .into_any_element()
            }
            Rows::Stashes(list) => {
                let stash = list.get(i)?.clone();
                let selected = self.selected_stash == Some(stash.index) && self.panel_open;
                let show = stash.clone();
                row(stash_cells(&stash, cx), selected)
                    .on_click(cx.listener(move |this, _, _, cx| this.show_stash(&show, cx)))
                    .context_menu(move |menu, _, cx| {
                        Self::stash_menu(weak.clone(), stash.clone(), menu, cx)
                    })
                    .into_any_element()
            }
            Rows::Runs(list) => {
                let run = list.get(i)?.clone();
                let selected = self.run_shown(run.id, cx);
                row(run_cells(&run, cx), selected)
                    .on_click(cx.listener(move |this, _, _, cx| this.open_run(run.clone(), cx)))
                    .into_any_element()
            }
        })
    }

    /// A branch or a tag.
    fn ref_cells(
        &self,
        section: Section,
        r: &Ref,
        on_remote: &HashSet<String>,
        cx: &App,
    ) -> Vec<Div> {
        let theme = cx.theme();
        let muted_fg = theme.muted_foreground;
        let commit = self.commit_at(r);
        let subject = text(commit.map_or(String::new(), |c| c.subject.clone()));
        let author = text(commit.map_or(String::new(), |c| c.author.clone())).text_color(muted_fg);
        let date = text(commit.map_or(String::new(), |c| i18n(cx).ago(c.time)));
        let date = date.text_color(muted_fg);
        if section == Section::Tags {
            let icon = Icon::new(crate::icons::TAG).xsmall().text_color(muted_fg);
            let short: String = r.target.chars().take(7).collect();
            let id = text(short)
                .font_family(theme.mono_font_family.clone())
                .text_xs()
                .text_color(muted_fg);
            return vec![
                marked(icon, text(r.name.clone())),
                id,
                subject,
                author,
                date,
            ];
        }
        let name = branch_of(r);
        let graph = self.loaded.as_ref().map(|l| &l.graph);
        let color = graph.map_or(muted_fg, |g| slot_color(g.slot(name), theme.is_dark()));
        let merged = graph.is_some_and(|g| name.is_some_and(|n| g.merged.contains(n)));
        let local = r.kind == RefKind::Local;
        let current = local && self.current_branch().as_deref() == Some(r.name.as_str());
        let place = match (local, on_remote.contains(&r.name)) {
            (true, true) => "table-both",
            (true, false) => "table-local",
            (false, _) => "table-remote",
        };
        let note = match (current, merged) {
            (true, _) => Some("table-current"),
            (_, true) => Some("merged"),
            _ => None,
        };
        let label = text(r.name.clone())
            .when(current, |d| d.font_weight(FontWeight::SEMIBOLD))
            .when(merged && !current, |d| d.text_color(muted_fg));
        let first = marked(dot(color), label).children(note.map(|id| {
            div()
                .flex_none()
                .text_xs()
                .text_color(muted_fg)
                .child(t(cx, id))
        }));
        let place = text(t(cx, place)).text_color(muted_fg);
        vec![first, place, subject, author, date]
    }

    /// "See more": the rest of a section's list is in its table.
    pub(super) fn see_more(
        &self,
        section: Section,
        hidden: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let label = ta(cx, "table-see-more", [("count", hidden.into())]);
        self.more_row(section, label, cx)
            .on_click(cx.listener(move |this, _, window, cx| this.open_table(section, window, cx)))
            .into_any_element()
    }

    /// The row under a section's list that shows more or less of it.
    pub(super) fn more_row(&self, section: Section, label: String, cx: &App) -> Stateful<Div> {
        let theme = cx.theme();
        let (hover, muted_fg) = (theme.list_hover, theme.muted_foreground);
        h_flex()
            .id(("see-more", section as usize))
            .ml(px(28.0))
            .mr_3()
            .my_0p5()
            .px_1p5()
            .h(px(22.0))
            .rounded_md()
            .text_xs()
            .text_color(muted_fg)
            .cursor_pointer()
            .hover(move |s| s.bg(hover))
            .child(label)
    }
}

fn pull_cells(pr: &PullRequest, cx: &App) -> Vec<Div> {
    let muted_fg = cx.theme().muted_foreground;
    let (color, state) = state_look(pr, cx);
    let checks = match checks_look(pr.checks, cx) {
        Some((color, icon, id)) => marked(
            Icon::new(icon).xsmall().text_color(color),
            text(t(cx, id)).text_color(muted_fg),
        ),
        None => div(),
    };
    vec![
        marked(
            div().text_color(muted_fg).child(format!("#{}", pr.number)),
            text(pr.title.clone()),
        ),
        text(pr.author.clone()).text_color(muted_fg),
        text(format!("{} → {}", pr.head, pr.base)).text_color(muted_fg),
        text(t(cx, state)).text_color(color),
        checks,
        text(i18n(cx).ago(pr.updated)).text_color(muted_fg),
    ]
}

fn stash_cells(stash: &Stash, cx: &App) -> Vec<Div> {
    let muted_fg = cx.theme().muted_foreground;
    let icon = Icon::new(IconName::Inbox).xsmall().text_color(muted_fg);
    vec![
        marked(icon, text(stash.message.clone())),
        text(stash.branch.clone().unwrap_or_default()).text_color(muted_fg),
        text(i18n(cx).ago(stash.time)).text_color(muted_fg),
    ]
}

fn run_cells(run: &Run, cx: &App) -> Vec<Div> {
    let muted_fg = cx.theme().muted_foreground;
    let (color, icon, state) = run_look(run.state, cx);
    let time = took(run.state, run.started, run.updated).unwrap_or_default();
    vec![
        marked(
            Icon::new(icon).xsmall().text_color(color),
            text(run.workflow.clone()),
        ),
        text(run.title.clone()),
        text(run.branch.clone()).text_color(muted_fg),
        text(t(cx, state)).text_color(color),
        text(time).text_color(muted_fg),
        text(i18n(cx).ago(run.updated)).text_color(muted_fg),
    ]
}

#[cfg(test)]
mod tests {
    use super::{BRANCHES, PULLS, RUNS, STASHES, TAGS, matching, parts};

    #[test]
    fn columns_fill_the_width() {
        for columns in [BRANCHES, PULLS, STASHES, TAGS, RUNS] {
            for width in [320.0, 500.0, 600.0, 1200.0] {
                let sum: f32 = parts(columns, width).iter().flatten().sum();
                assert!((sum - 1.0).abs() < 0.001, "{columns:?}: {sum}");
            }
            assert!(parts(columns, 1200.0).iter().all(Option::is_some));
            let least = parts(columns, 320.0).iter().flatten().count();
            assert!((2..=3).contains(&least), "{columns:?}: {least}");
        }
    }

    #[test]
    fn filter_looks_in_every_text() {
        let list = ["Main\nAna", "feat/login\nBruno"];
        let found = |q: &str| matching(&list, q, |s| s.to_string()).len();
        assert_eq!((found(""), found("ana"), found("LOGIN")), (2, 1, 0));
        assert_eq!((found("login"), found("zzz")), (1, 0));
    }
}
