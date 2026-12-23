//! The form that makes a Jira card and, when asked, its branch: a title,
//! the project and type, whether it is the person's, and the branch's name
//! as it will be (only the number is Jira's to give). It stays open while
//! Jira answers and shows errors inside.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::component::button::Button;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Sizable as _, WindowExt as _, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use rumbo_core::account::AccountError;
use rumbo_core::jira::{Card, CardType, Login, NewCard, Project};
use rumbo_core::tasks;

use crate::branch_prefix;
use crate::jira_account::explain;
use crate::state::{settings, t, ta};

/// How to open a [`TaskForm`].
pub struct TaskSpec {
    pub login: Login,
    pub title: String,
    /// The project to start with (the board's), if known.
    pub project: Option<String>,
    /// The column it was asked from: its name and statuses.
    pub column: Option<(String, Vec<String>)>,
    /// The repository that can get a branch, and whether the box starts
    /// checked.
    pub branch: Option<(String, bool)>,
    /// The branch prefix to start with; `None` is the one used last.
    pub prefix: Option<String>,
}

/// Runs with the new card and, to make its branch too, the prefix chosen
/// for it (empty for none).
type Done = Rc<dyn Fn(Card, Option<String>, &mut Window, &mut App)>;

pub struct TaskForm {
    login: Login,
    title: Entity<InputState>,
    /// `None` while they are read.
    projects: Option<Vec<Project>>,
    project: Option<Project>,
    types: Vec<CardType>,
    kind: Option<CardType>,
    mine: bool,
    column: Option<(String, Vec<String>)>,
    repo: Option<String>,
    branch: bool,
    prefix: String,
    busy: bool,
    error: Option<String>,
    on_done: Done,
    _subscription: Subscription,
}

/// What went wrong, with Jira's own words when it gave them.
fn problem(e: &AccountError, cx: &App) -> String {
    match e {
        AccountError::Other(text) if text.starts_with("Jira: ") => text.clone(),
        e => explain(e, cx),
    }
}

/// A card title from what was typed as a branch name: `feature/fix-login`
/// gives `Fix login`. Text with spaces is already a title.
pub fn title_from_branch(name: &str) -> String {
    let name = name.trim();
    if name.contains(char::is_whitespace) {
        return name.to_string();
    }
    let words = name
        .rsplit('/')
        .next()
        .unwrap_or_default()
        .replace(['-', '_'], " ");
    let words = words.trim();
    let mut chars = words.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

impl TaskForm {
    pub fn open(
        spec: TaskSpec,
        window: &mut Window,
        cx: &mut App,
        on_done: impl Fn(Card, Option<String>, &mut Window, &mut App) + 'static,
    ) {
        let with_branch = spec.branch.as_ref().is_some_and(|b| b.1);
        let heading = t(
            cx,
            if with_branch {
                "task-new-with-branch"
            } else {
                "task-new"
            },
        );
        let wanted = spec.project.clone();
        let form = cx.new(|cx| {
            let title = cx.new(|cx| {
                let mut s = InputState::new(window, cx).placeholder(t(cx, "task-title"));
                s.set_value(spec.title, window, cx);
                s
            });
            let subscription = cx.subscribe_in(
                &title,
                window,
                |this: &mut TaskForm, _, e: &InputEvent, window, cx| match e {
                    InputEvent::PressEnter { .. } => this.submit(window, cx),
                    InputEvent::Change => {
                        this.error = None;
                        cx.notify();
                    }
                    _ => {}
                },
            );
            let (repo, branch) = match spec.branch {
                Some((repo, on)) => (Some(repo), on),
                None => (None, false),
            };
            let form = TaskForm {
                login: spec.login,
                title,
                projects: None,
                project: None,
                types: Vec::new(),
                kind: None,
                mine: true,
                column: spec.column,
                repo,
                branch,
                prefix: spec.prefix.unwrap_or_else(|| branch_prefix::start(cx)),
                busy: false,
                error: None,
                on_done: Rc::new(on_done),
                _subscription: subscription,
            };
            form.load_projects(wanted, cx);
            form
        });
        let (ok, cancel) = (t(cx, "task-create"), t(cx, "cancel"));
        let first = Cell::new(true);
        window.open_alert_dialog(cx, move |alert, window, cx| {
            if first.replace(false) {
                let input = form.read(cx).title.clone();
                input.update(cx, |s, cx| s.focus(window, cx));
            }
            let form_ok = form.clone();
            alert
                .width(px(480.0))
                .title(SharedString::from(heading.clone()))
                .child(form.clone())
                .confirm()
                .ok_text(ok.clone())
                .cancel_text(cancel.clone())
                .on_ok(move |_, window, cx| {
                    // It closes on its own once Jira made the card.
                    form_ok.update(cx, |f, cx| f.submit(window, cx));
                    false
                })
        });
    }

    fn load_projects(&self, wanted: Option<String>, cx: &mut Context<Self>) {
        let login = self.login.clone();
        let task = cx
            .background_executor()
            .spawn(async move { login.projects() });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                match result {
                    Ok(projects) => {
                        let project = projects
                            .iter()
                            .find(|p| Some(&p.key) == wanted.as_ref())
                            .or(projects.first())
                            .cloned();
                        if projects.is_empty() {
                            this.error = Some(t(cx, "task-no-projects"));
                        }
                        this.projects = Some(projects);
                        if let Some(p) = project {
                            this.choose_project(p, cx);
                        }
                    }
                    Err(e) => this.error = Some(problem(&e, cx)),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn choose_project(&mut self, project: Project, cx: &mut Context<Self>) {
        let (login, key) = (self.login.clone(), project.key.clone());
        self.project = Some(project);
        self.types.clear();
        self.kind = None;
        self.error = None;
        let k = key.clone();
        let task = cx
            .background_executor()
            .spawn(async move { login.card_types(&k) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                // Another project was chosen meanwhile.
                if this.project.as_ref().is_none_or(|p| p.key != key) {
                    return;
                }
                match result {
                    Ok(types) => {
                        this.kind = types.first().cloned();
                        this.types = types;
                    }
                    Err(e) => this.error = Some(problem(&e, cx)),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let title = self.title.read(cx).value().trim().to_string();
        if title.is_empty() {
            self.error = Some(t(cx, "task-title-empty"));
            cx.notify();
            return;
        }
        let (Some(project), Some(kind)) = (self.project.clone(), self.kind.clone()) else {
            // Still reading them, or it failed and says why already.
            return;
        };
        self.busy = true;
        self.error = None;
        cx.notify();
        let new = NewCard {
            project: project.key.clone(),
            kind,
            title,
            mine: self.mine,
            statuses: self.column.clone().map(|c| c.1).unwrap_or_default(),
        };
        let login = self.login.clone();
        let task = cx
            .background_executor()
            .spawn(async move { login.create_card(&new) });
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            this.update_in(cx, |this, window, cx| {
                this.busy = false;
                match result {
                    Ok(card) => {
                        window.close_dialog(cx);
                        let branch =
                            (this.branch && this.repo.is_some()).then(|| this.prefix.clone());
                        if let Some(prefix) = &branch {
                            branch_prefix::remember(prefix, cx);
                        }
                        (this.on_done.clone())(card, branch, window, cx);
                    }
                    Err(e) => this.error = Some(problem(&e, cx)),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

impl Render for TaskForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let (muted_fg, danger, mono) = (
            theme.muted_foreground,
            theme.danger,
            theme.mono_font_family.clone(),
        );
        let loading = t(cx, "task-loading");
        let weak = cx.entity().downgrade();
        let projects = self.projects.clone().unwrap_or_default();
        let chosen = self.project.as_ref().map(|p| p.key.clone());
        let project = Button::new("task-project")
            .outline()
            .small()
            .label(match &self.project {
                Some(p) => format!("{} ({})", p.name, p.key),
                None => loading.clone(),
            })
            .dropdown_caret(true)
            .disabled(self.busy || projects.is_empty())
            .dropdown_menu(move |mut menu, _, _| {
                for p in &projects {
                    let (weak, project) = (weak.clone(), p.clone());
                    menu = menu.item(
                        PopupMenuItem::new(format!("{} ({})", p.name, p.key))
                            .checked(Some(&p.key) == chosen.as_ref())
                            .on_click(move |_, _, cx| {
                                let p = project.clone();
                                weak.update(cx, |this, cx| this.choose_project(p, cx)).ok();
                            }),
                    );
                }
                menu
            });
        let weak = cx.entity().downgrade();
        let types = self.types.clone();
        let chosen = self.kind.clone();
        let kind = Button::new("task-type")
            .outline()
            .small()
            .label(self.kind.as_ref().map_or(loading, |k| k.name.clone()))
            .dropdown_caret(true)
            .disabled(self.busy || types.is_empty())
            .dropdown_menu(move |mut menu, _, _| {
                for k in &types {
                    let (weak, kind) = (weak.clone(), k.clone());
                    menu = menu.item(
                        PopupMenuItem::new(k.name.clone())
                            .checked(Some(k) == chosen.as_ref())
                            .on_click(move |_, _, cx| {
                                let k = kind.clone();
                                weak.update(cx, |this, cx| {
                                    this.kind = Some(k);
                                    cx.notify();
                                })
                                .ok();
                            }),
                    );
                }
                menu
            });
        // The number is known only once Jira makes the card.
        let preview = self.branch.then(|| {
            let format = settings(cx).branch_format.clone().unwrap_or_default();
            let key = self.project.as_ref().map_or("…", |p| p.key.as_str());
            let name =
                tasks::branch_name(&format, &format!("{key}-N"), &self.title.read(cx).value());
            tasks::with_prefix(&name, &self.prefix, &branch_prefix::list(cx))
        });
        let prefixes = branch_prefix::list(cx);
        let picker = (self.branch && !prefixes.is_empty()).then(|| {
            let weak = cx.entity().downgrade();
            let pick = move |prefix: String, _: &mut Window, cx: &mut App| {
                weak.update(cx, |this, cx| {
                    this.prefix = prefix;
                    cx.notify();
                })
                .ok();
            };
            branch_prefix::picker(&prefixes, &self.prefix, self.busy, pick, cx).pl(px(24.0))
        });
        v_flex()
            .gap_3()
            .pt_1()
            .child(Input::new(&self.title).disabled(self.busy))
            .child(h_flex().gap_2().child(project).child(kind))
            .children(self.column.as_ref().map(|(name, _)| {
                div().text_xs().text_color(muted_fg).child(ta(
                    cx,
                    "task-in-column",
                    [("column", name.clone().into())],
                ))
            }))
            .child(
                Checkbox::new("task-mine")
                    .small()
                    .checked(self.mine)
                    .label(t(cx, "task-mine"))
                    .on_click(cx.listener(|this, on: &bool, _, cx| {
                        this.mine = *on;
                        cx.notify();
                    })),
            )
            .children(self.repo.clone().map(|repo| {
                Checkbox::new("task-with-branch")
                    .small()
                    .checked(self.branch)
                    .label(ta(cx, "task-also-branch", [("repo", repo.into())]))
                    .on_click(cx.listener(|this, on: &bool, _, cx| {
                        this.branch = *on;
                        cx.notify();
                    }))
            }))
            .children(picker)
            .children(preview.map(|name| {
                div()
                    .pl(px(24.0))
                    .text_xs()
                    .font_family(mono)
                    .text_color(muted_fg)
                    .child(name)
            }))
            .when(self.busy, |d| {
                d.child(
                    div()
                        .text_xs()
                        .text_color(muted_fg)
                        .child(t(cx, "task-creating")),
                )
            })
            .when_some(self.error.clone(), |d, e| {
                d.child(div().text_xs().text_color(danger).child(e))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::title_from_branch;

    #[test]
    fn titles_from_branch_names() {
        assert_eq!(title_from_branch("feature/fix-login"), "Fix login");
        assert_eq!(title_from_branch("ñandu_rápido"), "Ñandu rápido");
        assert_eq!(title_from_branch(" Fix the a-b "), "Fix the a-b");
        assert_eq!(title_from_branch(""), "");
    }
}
