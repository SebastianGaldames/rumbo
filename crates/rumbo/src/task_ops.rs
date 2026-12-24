//! Tasks in the repository view: the person's Jira cards in the left
//! column, making a branch from one (and offering to move the card along)
//! and the card the current branch belongs to. Jira is asked only when the
//! section is opened or refreshed, or when a branch is made from a card.

use std::rc::Rc;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::{ContextMenuExt as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::{ActiveTheme as _, Icon, IconName, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use rumbo_core::RefKind;
use rumbo_core::jira::{Card, Login, Move, Stage};
use rumbo_core::tasks;

use super::{RepoView, Section};
use crate::board::stage_color;
use crate::branch_prefix;
use crate::jira_account::explain;
use crate::jira_link::{login_for, place_of};
use crate::ops::{Choice, Link, choose, notify_info, notify_ok};
use crate::state::{settings, t, ta};
use crate::task_delete::{self, Done};
use crate::task_form::{TaskForm, TaskSpec, title_from_branch};

/// How many the left column shows until asked for all.
const FIRST: usize = 5;

#[derive(Default)]
enum Status {
    /// Not asked yet: the section was never opened.
    #[default]
    Idle,
    Loading,
    Ready(Rc<Vec<Card>>),
    Failed(String),
}

/// Task state of one repository view.
#[derive(Default)]
pub struct Tasks {
    status: Status,
    /// Whose cards these are: another account reads them again.
    login: Option<Login>,
    /// The section lists them all, not only the first.
    all: bool,
    generation: u64,
}

impl Tasks {
    pub fn count(&self) -> Option<usize> {
        match &self.status {
            Status::Ready(cards) => Some(cards.len()),
            _ => None,
        }
    }
}

impl RepoView {
    /// The Jira of the repository's folder.
    pub(super) fn jira(&self, cx: &App) -> Option<Login> {
        login_for(&place_of(&self.path, cx).0, cx)
    }

    /// Asks which Jira the repository's folder uses.
    fn choose_jira(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (place, name) = place_of(&self.path, cx);
        crate::jira_link::open(place, name, window, cx);
    }

    /// Loads the cards the first time the section is shown, and again
    /// after connecting another account.
    pub(super) fn ensure_tasks(&mut self, cx: &mut Context<Self>) {
        if matches!(self.tasks.status, Status::Idle) || self.tasks.login != self.jira(cx) {
            self.load_tasks(cx);
        }
    }

    pub(super) fn load_tasks(&mut self, cx: &mut Context<Self>) {
        self.tasks.generation += 1;
        let generation = self.tasks.generation;
        self.tasks.login = self.jira(cx);
        let Some(login) = self.tasks.login.clone() else {
            self.tasks.status = Status::Idle;
            return;
        };
        self.tasks.status = Status::Loading;
        let task = cx
            .background_executor()
            .spawn(async move { login.my_cards() });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                if this.tasks.generation != generation {
                    return;
                }
                this.tasks.status = match result {
                    Ok(cards) => Status::Ready(Rc::new(cards)),
                    Err(e) => Status::Failed(explain(&e, cx)),
                };
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// The key of the card a branch is for, of the projects the folder
    /// uses.
    pub(super) fn task_of(&self, branch: &str, cx: &App) -> Option<String> {
        let login = self.jira(cx)?;
        tasks::find_key(branch, &login.projects)
            .filter(|k| k.rsplit_once('-').is_some_and(|(p, _)| login.covers(p)))
    }

    /// A pull request title that carries the branch's card key.
    pub(super) fn title_with_task(&self, title: String, branch: &str, cx: &App) -> String {
        match self.task_of(branch, cx) {
            Some(key) if !title.to_uppercase().contains(&key) => format!("{key} {title}"),
            _ => title,
        }
    }

    /// Makes a branch for a card, named with the chosen format. When there
    /// is already a branch for it, switches to that one.
    pub fn branch_from_card(&mut self, card: Card, window: &mut Window, cx: &mut Context<Self>) {
        if self.loaded.is_none() {
            return;
        }
        let known: Vec<String> = card
            .key
            .rsplit_once('-')
            .map(|(p, _)| p.to_string())
            .into_iter()
            .collect();
        let existing = self
            .names_of(RefKind::Local)
            .into_iter()
            .find(|b| tasks::find_key(b, &known).as_deref() == Some(card.key.as_str()));
        if let Some(branch) = existing {
            return self.switch_to(branch, window, cx);
        }
        let format = settings(cx).branch_format.clone().unwrap_or_default();
        let name = tasks::branch_name(&format, &card.key, &card.title);
        let name = tasks::with_prefix(&name, &branch_prefix::start(cx), &branch_prefix::list(cx));
        self.branch_form(
            None,
            name,
            Some(Box::new(move |this, window, cx| {
                this.offer_move(card, window, cx)
            })),
            window,
            cx,
        );
    }

    /// Asks how to delete a card: alone, or with its branch when this
    /// repository has one. `done` runs after Jira answers.
    pub fn delete_task(
        &mut self,
        card: Card,
        done: Option<Done>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(login) = self.jira(cx) else {
            return;
        };
        self.after_task_delete = done;
        let branch = self
            .names_of(RefKind::Local)
            .into_iter()
            .find(|b| self.task_of(b, cx).as_deref() == Some(card.key.as_str()))
            .filter(|b| self.can_delete_branch(b));
        let Some(branch) = branch else {
            let done = self.task_deleted(cx);
            return task_delete::ask(login, card.key, card.title, done, window, cx);
        };
        let mut body = ta(
            cx,
            "task-delete-body",
            [("title", card.title.clone().into())],
        );
        let about = ta(cx, "task-delete-branch", [("name", branch.clone().into())]);
        body = format!("{body} {about}");
        if let Some(leaving) = self.leaving_text(&branch, cx) {
            body = format!("{body} {leaving}");
        }
        let (weak, key) = (cx.entity().downgrade(), card.key.clone());
        let both = Choice::new(t(cx, "task-delete-with-branch"), false, {
            let (weak, key) = (weak.clone(), key.clone());
            move |window, cx| {
                let (branch, key) = (branch.clone(), key.clone());
                weak.update(cx, |this, cx| {
                    this.remove_branch(branch, Some(key), window, cx)
                })
                .ok();
            }
        });
        let only = Choice::new(t(cx, "task-delete-only"), true, move |window, cx| {
            let key = key.clone();
            weak.update(cx, |this, cx| this.run_delete_task(key, window, cx))
                .ok();
        });
        choose(
            window,
            ta(cx, "task-delete-title", [("key", card.key.into())]),
            body,
            vec![both, only],
            cx,
        );
    }

    /// Deletes a card the person already agreed to delete.
    pub(super) fn run_delete_task(
        &mut self,
        key: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(login) = self.jira(cx) {
            let done = self.task_deleted(cx);
            task_delete::run(login, key, done, window, cx);
        }
    }

    /// Opens a card in Rumbo.
    fn open_task(&mut self, key: String, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(login) = self.jira(cx) {
            let changed = self.task_deleted(cx);
            crate::task_view::open(login, key, changed, window, cx);
        }
    }

    /// Reads the cards again here, and wherever the deletion was asked.
    fn task_deleted(&mut self, cx: &mut Context<Self>) -> Done {
        let (weak, then) = (cx.entity().downgrade(), self.after_task_delete.take());
        Rc::new(move |window, cx| {
            weak.update(cx, |this, cx| {
                if !matches!(this.tasks.status, Status::Idle) {
                    this.load_tasks(cx);
                }
            })
            .ok();
            if let Some(then) = &then {
                then(window, cx);
            }
        })
    }

    /// The "new branch" form's way to make the card too.
    pub(super) fn task_link(
        &self,
        start: Option<String>,
        cx: &Context<Self>,
    ) -> Option<(String, Link)> {
        self.jira(cx)?;
        let weak = cx.entity().downgrade();
        let run = move |typed: String, window: &mut Window, cx: &mut App| {
            let start = start.clone();
            // A prefix already picked there stays picked.
            let known = branch_prefix::list(cx);
            let (prefix, name) = tasks::split_prefix(&typed, &known);
            let title = title_from_branch(name);
            let prefix = (!prefix.is_empty()).then(|| prefix.to_string());
            weak.update(cx, |this, cx| {
                this.new_task(title, start, true, prefix, window, cx)
            })
            .ok();
        };
        Some((t(cx, "branch-with-task"), Rc::new(run)))
    }

    /// Asks for a card to make in Jira, and its branch at `start` when
    /// `branch` stays checked.
    pub(super) fn new_task(
        &mut self,
        title: String,
        start: Option<String>,
        branch: bool,
        prefix: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(login) = self.jira(cx) else {
            return;
        };
        let spec = TaskSpec {
            login,
            title,
            project: None,
            column: None,
            branch: Some((self.name(), branch)),
            prefix,
        };
        let weak = cx.entity().downgrade();
        TaskForm::open(spec, window, cx, move |card, branch, window, cx| {
            let start = start.clone();
            weak.update(cx, |this, cx| {
                this.task_created(card, start, branch, window, cx)
            })
            .ok();
        });
    }

    /// A card was just made in Rumbo: says so and makes its branch when
    /// asked (`branch` is its prefix), with the name the form showed.
    pub fn task_created(
        &mut self,
        card: Card,
        start: Option<String>,
        branch: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        notify_ok(
            window,
            ta(cx, "task-created", [("key", card.key.clone().into())]),
            cx,
        );
        if !matches!(self.tasks.status, Status::Idle) {
            self.load_tasks(cx);
        }
        if let Some(prefix) = branch {
            let format = settings(cx).branch_format.clone().unwrap_or_default();
            let name = tasks::branch_name(&format, &card.key, &card.title);
            let name = tasks::with_prefix(&name, &prefix, &branch_prefix::list(cx));
            let then: super::repo_ops::AfterPush =
                Box::new(move |this, window, cx| this.offer_move(card, window, cx));
            self.create_branch(name, start, true, Some(then), window, cx);
        }
    }

    /// After making a card's branch: offers to move a card not started yet
    /// to one of the statuses for work in progress.
    fn offer_move(&mut self, card: Card, window: &mut Window, cx: &mut Context<Self>) {
        if card.stage != Stage::ToDo {
            return;
        }
        let Some(login) = self.jira(cx) else {
            return;
        };
        let (l, key) = (login.clone(), card.key.clone());
        let task = cx.background_executor().spawn(async move { l.moves(&key) });
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            this.update_in(cx, |_, window, cx| {
                let moves: Vec<Move> = match result {
                    Ok(m) => m.into_iter().filter(|m| m.stage == Stage::Doing).collect(),
                    Err(e) => return notify_info(window, explain(&e, cx), cx),
                };
                if moves.is_empty() {
                    return;
                }
                let weak = cx.entity().downgrade();
                let choices = moves
                    .into_iter()
                    .take(3)
                    .enumerate()
                    .map(|(i, m)| {
                        let (weak, login, key) = (weak.clone(), login.clone(), card.key.clone());
                        Choice::new(m.status.clone(), i == 0, move |window, cx| {
                            let (login, key, m) = (login.clone(), key.clone(), m.clone());
                            weak.update(cx, |this, cx| this.move_task(login, key, m, window, cx))
                                .ok();
                        })
                    })
                    .collect();
                choose(
                    window,
                    ta(cx, "task-offer-title", [("key", card.key.clone().into())]),
                    ta(
                        cx,
                        "task-offer-body",
                        [("status", card.status.clone().into())],
                    ),
                    choices,
                    cx,
                );
            })
            .ok();
        })
        .detach();
    }

    fn move_task(
        &mut self,
        login: Login,
        key: String,
        to: Move,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (k, id) = (key.clone(), to.id.clone());
        let task = cx
            .background_executor()
            .spawn(async move { login.apply_move(&k, &id) });
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            this.update_in(cx, |this, window, cx| match result {
                Ok(()) => {
                    let args = [("key", key.into()), ("column", to.status.into())];
                    notify_ok(window, ta(cx, "board-moved", args), cx);
                    if !matches!(this.tasks.status, Status::Idle) {
                        this.load_tasks(cx);
                    }
                }
                Err(e) => notify_info(window, explain(&e, cx), cx),
            })
            .ok();
        })
        .detach();
    }

    // Rendering.

    /// The current branch's card, in the action bar: opens the board.
    pub(super) fn render_branch_task(&self, cx: &App) -> Option<AnyElement> {
        let key = self.task_of(&self.current_branch()?, cx)?;
        Some(
            Button::new("branch-task")
                .ghost()
                .xsmall()
                .icon(Icon::new(crate::icons::TASKS))
                .label(key)
                .tooltip(t(cx, "task-of-branch"))
                .on_click(|_, window, cx| {
                    window.dispatch_action(Box::new(crate::actions::ShowBoard), cx)
                })
                .into_any_element(),
        )
    }

    pub(super) fn task_header_buttons(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if self.jira(cx).is_none() {
            return Vec::new();
        }
        vec![
            Button::new("tasks-board")
                .ghost()
                .xsmall()
                .icon(Icon::new(crate::icons::TASKS))
                .tooltip(t(cx, "board-tip"))
                .on_click(|_, window, cx| {
                    cx.stop_propagation();
                    window.dispatch_action(Box::new(crate::actions::ShowBoard), cx);
                })
                .into_any_element(),
            Button::new("tasks-refresh")
                .ghost()
                .xsmall()
                .icon(if matches!(self.tasks.status, Status::Loading) {
                    IconName::LoaderCircle
                } else {
                    IconName::RefreshCw
                })
                .tooltip(t(cx, "tasks-refresh"))
                .on_click(cx.listener(|this, _, _, cx| {
                    cx.stop_propagation();
                    this.open[Section::Tasks as usize] = true;
                    this.load_tasks(cx);
                }))
                .into_any_element(),
            Button::new("tasks-new")
                .ghost()
                .xsmall()
                .icon(IconName::Plus)
                .tooltip(t(cx, "task-new"))
                .on_click(cx.listener(|this, _, window, cx| {
                    cx.stop_propagation();
                    this.new_task(String::new(), None, false, None, window, cx)
                }))
                .into_any_element(),
        ]
    }

    /// The section's content in the left column.
    pub(super) fn render_tasks(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(login) = self.jira(cx) else {
            let muted_fg = cx.theme().muted_foreground;
            let name = place_of(&self.path, cx).1;
            return vec![
                v_flex()
                    .pl(px(28.0))
                    .pr_3()
                    .pb_2()
                    .gap_1p5()
                    .items_start()
                    .text_xs()
                    .text_color(muted_fg)
                    .child(ta(cx, "tasks-no-jira", [("name", name.into())]))
                    .child(
                        Button::new("tasks-choose-jira")
                            .outline()
                            .xsmall()
                            .label(t(cx, "jira-link-choose"))
                            .on_click(cx.listener(|this, _, w, cx| this.choose_jira(w, cx))),
                    )
                    .into_any_element(),
            ];
        };
        // The folder's Jira was chosen or changed with the section open.
        if self.tasks.login.as_ref() != Some(&login) {
            self.load_tasks(cx);
        }
        let theme = cx.theme();
        let (muted_fg, danger) = (theme.muted_foreground, theme.danger);
        let note = |text: String, color: Hsla| {
            div()
                .pl(px(28.0))
                .pr_3()
                .pb_1()
                .text_xs()
                .text_color(color)
                .child(text)
                .into_any_element()
        };
        match &self.tasks.status {
            Status::Idle | Status::Loading => vec![crate::skeletons::list(3)],
            Status::Failed(e) => vec![note(e.clone(), danger)],
            Status::Ready(cards) if cards.is_empty() => vec![note(t(cx, "tasks-none"), muted_fg)],
            Status::Ready(cards) => {
                let cards = cards.clone();
                let site = self.jira(cx).map(|j| j.site);
                let all = self.tasks.all;
                let mut out: Vec<AnyElement> = cards
                    .iter()
                    .take(if all { cards.len() } else { FIRST })
                    .enumerate()
                    .map(|(i, c)| self.task_row(i, c, site.as_deref().unwrap_or_default(), cx))
                    .collect();
                if cards.len() > FIRST {
                    let label = if all {
                        t(cx, "branches-show-fewer")
                    } else {
                        ta(
                            cx,
                            "table-see-more",
                            [("count", (cards.len() - FIRST).into())],
                        )
                    };
                    let more = self.more_row(Section::Tasks, label, cx);
                    let toggle = cx.listener(|this, _, _, cx| {
                        this.tasks.all = !this.tasks.all;
                        cx.notify();
                    });
                    out.push(more.on_click(toggle).into_any_element());
                }
                out
            }
        }
    }

    fn task_row(&self, i: usize, card: &Card, site: &str, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let (hover, muted_fg, fg) = (theme.list_hover, theme.muted_foreground, theme.foreground);
        let color = stage_color(card.stage, cx);
        let url = card.url(site);
        let weak = cx.entity().downgrade();
        let (menu_card, menu_url, button_card) = (card.clone(), url, card.clone());
        let open_key = card.key.clone();
        h_flex()
            .id(("task", i))
            .group("task")
            .pl(px(28.0))
            .pr_2()
            .py_1()
            .gap_2()
            .items_start()
            .rounded_md()
            .cursor_pointer()
            .hover(move |s| s.bg(hover))
            .on_click(
                cx.listener(move |this, _, window, cx| {
                    this.open_task(open_key.clone(), window, cx)
                }),
            )
            .child(
                div()
                    .flex_none()
                    .mt(px(5.0))
                    .size(px(8.0))
                    .rounded_full()
                    .border_1()
                    .border_color(color)
                    .when(card.stage != Stage::ToDo, |d| d.bg(color)),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_sm()
                            .text_color(fg)
                            .truncate()
                            .child(card.title.clone()),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(muted_fg)
                            .truncate()
                            .child(format!("{} · {}", card.key, card.status)),
                    ),
            )
            .child(
                div()
                    .flex_none()
                    .invisible()
                    .group_hover("task", |s| s.visible())
                    .child(
                        Button::new(("task-branch", i))
                            .ghost()
                            .xsmall()
                            .icon(Icon::new(crate::icons::NEW_BRANCH))
                            .tooltip(t(cx, "task-branch"))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.branch_from_card(button_card.clone(), window, cx)
                            })),
                    ),
            )
            .context_menu(move |menu, _, cx| {
                Self::task_menu(weak.clone(), menu_card.clone(), menu_url.clone(), menu, cx)
            })
            .into_any_element()
    }

    /// What can be done with a card.
    fn task_menu(
        weak: WeakEntity<Self>,
        card: Card,
        url: String,
        menu: PopupMenu,
        cx: &App,
    ) -> PopupMenu {
        let (delete_weak, delete_card) = (weak.clone(), card.clone());
        menu.item(
            PopupMenuItem::new(t(cx, "task-branch"))
                .icon(Icon::new(crate::icons::NEW_BRANCH))
                .on_click(move |_, window, cx| {
                    let card = card.clone();
                    weak.update(cx, |this, cx| this.branch_from_card(card, window, cx))
                        .ok();
                }),
        )
        .item(
            PopupMenuItem::new(t(cx, "task-open"))
                .icon(Icon::new(crate::icons::BROWSER))
                .on_click(move |_, _, cx| cx.open_url(&url)),
        )
        .separator()
        .item(
            PopupMenuItem::new(t(cx, "task-delete")).on_click(move |_, window, cx| {
                let card = delete_card.clone();
                delete_weak
                    .update(cx, |this, cx| this.delete_task(card, None, window, cx))
                    .ok();
            }),
        )
    }
}
