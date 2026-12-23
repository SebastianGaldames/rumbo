//! The form that makes a Jira card and, when asked, its branch: a title,
//! the project and type, and, when wanted, the rest of the card
//! (description, files, subtasks and links to other cards); whether it is
//! the person's, and the branch's name as it will be (only the number is
//! Jira's to give). It stays open while Jira answers and shows errors
//! inside. Nothing goes to Jira until the person creates it.

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::dialog::Confirm;
use gpui_kit::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, IconName, Sizable as _, WindowExt as _, h_flex,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use rumbo_core::jira::card::{Extras, LinkKind, Missed, Related};
use rumbo_core::jira::{Card, CardType, Login, NewCard, Project, Stage};
use rumbo_core::tasks;

use crate::branch_prefix;
use crate::ops::notify_info;
use crate::state::{settings, t, ta};
use crate::task_links::{LinkPicker, Picked};
use crate::task_view::{dot, problem, section, size_text};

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
    description: Entity<TextareaState>,
    /// Files to upload, with their size.
    files: Vec<(PathBuf, u64)>,
    subtasks: Vec<String>,
    /// The subtask being written, when its box is open.
    subtask: Entity<InputState>,
    adding_subtask: bool,
    links: Vec<(LinkKind, Related)>,
    picker: Entity<LinkPicker>,
    adding_link: bool,
    /// The person was told that closing drops what they wrote.
    warned: bool,
    scroll: ScrollHandle,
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
    _subscriptions: Vec<Subscription>,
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
            let description = cx.new(|cx| {
                TextareaState::new(window, cx)
                    .auto_grow(3, 10)
                    .placeholder(t(cx, "task-description-placeholder"))
            });
            let subtask = cx.new(|cx| {
                InputState::new(window, cx).placeholder(t(cx, "task-subtask-placeholder"))
            });
            let picker = cx.new(|cx| LinkPicker::new(spec.login.clone(), window, cx));
            let on_title = cx.subscribe_in(
                &title,
                window,
                |this: &mut TaskForm, _, e: &InputEvent, window, cx| match e {
                    InputEvent::PressEnter { .. } => this.submit(window, cx),
                    InputEvent::Change => {
                        this.error = None;
                        this.warned = false;
                        cx.notify();
                    }
                    _ => {}
                },
            );
            let on_subtask = cx.subscribe_in(
                &subtask,
                window,
                |this: &mut TaskForm, _, e: &InputEvent, window, cx| {
                    if matches!(e, InputEvent::PressEnter { .. }) {
                        this.add_subtask(window, cx);
                    }
                },
            );
            // Going on writing: the warning about closing no longer counts.
            let on_text = cx.subscribe(
                &description,
                |this: &mut TaskForm, _, e: &InputEvent, cx| {
                    if matches!(e, InputEvent::Change) && std::mem::take(&mut this.warned) {
                        this.error = None;
                        cx.notify();
                    }
                },
            );
            let on_link = cx.subscribe(&picker, |this: &mut TaskForm, _, e: &Picked, cx| {
                this.links.push((e.kind.clone(), e.card.clone()));
                this.adding_link = false;
                cx.notify();
            });
            // Its results are the last thing in the list: keep them in view.
            let on_search = cx.observe(&picker, |this: &mut TaskForm, _, cx| {
                if this.adding_link {
                    this.scroll.scroll_to_bottom();
                    cx.notify();
                }
            });
            let (repo, branch) = match spec.branch {
                Some((repo, on)) => (Some(repo), on),
                None => (None, false),
            };
            let form = TaskForm {
                login: spec.login,
                title,
                description,
                files: Vec::new(),
                subtasks: Vec::new(),
                subtask,
                adding_subtask: false,
                links: Vec::new(),
                picker,
                adding_link: false,
                warned: false,
                scroll: ScrollHandle::new(),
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
                _subscriptions: vec![on_title, on_text, on_subtask, on_link, on_search],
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
            let (form_ok, form_cancel) = (form.clone(), form.clone());
            alert
                .width(px(640.0))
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
                .on_cancel(move |_, _, cx| form_cancel.update(cx, |f, cx| f.may_close(cx)))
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

    /// Whether the form can close: not while Jira is making the card, and
    /// the first time with more than a title written it says so and stays.
    fn may_close(&mut self, cx: &mut Context<Self>) -> bool {
        if self.busy {
            return false;
        }
        let written = !self.description.read(cx).value().trim().is_empty()
            || !(self.files.is_empty() && self.subtasks.is_empty() && self.links.is_empty());
        if self.warned || !written {
            return true;
        }
        self.warned = true;
        self.error = Some(t(cx, "task-new-unsaved"));
        cx.notify();
        false
    }

    fn pick_files(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: None,
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else {
                return;
            };
            this.update(cx, |this, cx| {
                for path in paths {
                    if !this.files.iter().any(|(p, _)| *p == path) {
                        let size = std::fs::metadata(&path).map_or(0, |m| m.len());
                        this.files.push((path, size));
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Adds the subtask written, ready for the next one.
    fn add_subtask(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let title = self.subtask.read(cx).value().trim().to_string();
        if title.is_empty() || self.busy {
            return;
        }
        self.subtasks.push(title);
        self.subtask.update(cx, |s, cx| s.set_value("", window, cx));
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
        // A subtask written but not added counts too.
        if self.adding_subtask {
            self.add_subtask(window, cx);
        }
        self.busy = true;
        self.error = None;
        cx.notify();
        let extras = Extras {
            files: self.files.iter().map(|(p, _)| p.clone()).collect(),
            subtasks: self.subtasks.clone(),
            links: self
                .links
                .iter()
                .map(|(kind, card)| (kind.clone(), card.key.clone()))
                .collect(),
        };
        let new = NewCard {
            project: project.key.clone(),
            kind,
            title,
            description: self.description.read(cx).value().to_string(),
            mine: self.mine,
            statuses: self.column.clone().map(|c| c.1).unwrap_or_default(),
        };
        let login = self.login.clone();
        let task = cx.background_executor().spawn(async move {
            let card = login.create_card(&new)?;
            let missed = login.add_extras(&card.key, &extras);
            Ok((card, missed))
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            this.update_in(cx, |this, window, cx| {
                this.busy = false;
                match result {
                    Ok((card, missed)) => {
                        let missed = missed_text(&card.key, &missed, cx);
                        window.close_dialog(cx);
                        let branch =
                            (this.branch && this.repo.is_some()).then(|| this.prefix.clone());
                        if let Some(prefix) = &branch {
                            branch_prefix::remember(prefix, cx);
                        }
                        (this.on_done.clone())(card, branch, window, cx);
                        if let Some(text) = missed {
                            notify_info(window, text, cx);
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

    // Rendering.

    fn add_button(
        &self,
        id: &'static str,
        cx: &Context<Self>,
        run: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> Option<AnyElement> {
        Some(
            Button::new(id)
                .ghost()
                .xsmall()
                .icon(IconName::Plus)
                .label(t(cx, id))
                .disabled(self.busy)
                .on_click(cx.listener(move |this, _, window, cx| run(this, window, cx)))
                .into_any_element(),
        )
    }

    /// Something added, with a button to take it out again.
    fn row(
        &self,
        id: (&'static str, usize),
        start: AnyElement,
        name: String,
        end: Option<String>,
        cx: &Context<Self>,
        remove: impl Fn(&mut Self, usize) + 'static,
    ) -> AnyElement {
        let muted_fg = cx.theme().muted_foreground;
        let i = id.1;
        h_flex()
            .px_2()
            .py_0p5()
            .gap_2()
            .child(start)
            .child(div().flex_1().min_w_0().truncate().text_sm().child(name))
            .children(end.map(|e| div().flex_none().text_xs().text_color(muted_fg).child(e)))
            .child(
                Button::new(id)
                    .ghost()
                    .xsmall()
                    .icon(IconName::Close)
                    .tooltip(t(cx, "task-new-remove"))
                    .disabled(self.busy)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        remove(this, i);
                        cx.notify();
                    })),
            )
            .into_any_element()
    }

    /// The rest of the card, all optional.
    fn render_more(&self, cx: &mut Context<Self>) -> Div {
        let muted_fg = cx.theme().muted_foreground;
        let small = |text: String| div().flex_none().text_xs().text_color(muted_fg).child(text);
        let files: Vec<_> = (self.files.iter().enumerate())
            .map(|(i, (path, size))| {
                let name = path.file_name().unwrap_or(path.as_os_str());
                self.row(
                    ("new-file", i),
                    Icon::new(IconName::File)
                        .xsmall()
                        .text_color(muted_fg)
                        .into_any_element(),
                    name.to_string_lossy().into_owned(),
                    Some(size_text(*size)),
                    cx,
                    |this, i| drop(this.files.remove(i)),
                )
            })
            .collect();
        let subtasks: Vec<_> = (self.subtasks.iter().enumerate())
            .map(|(i, title)| {
                self.row(
                    ("new-subtask", i),
                    dot(Stage::ToDo, cx).into_any_element(),
                    title.clone(),
                    None,
                    cx,
                    |this, i| drop(this.subtasks.remove(i)),
                )
            })
            .collect();
        let links: Vec<_> = (self.links.iter().enumerate())
            .map(|(i, (kind, card))| {
                let start = h_flex()
                    .flex_none()
                    .gap_2()
                    .child(dot(card.stage, cx))
                    .child(small(kind.label.clone()))
                    .child(small(card.key.clone()));
                self.row(
                    ("new-link", i),
                    start.into_any_element(),
                    card.title.clone(),
                    None,
                    cx,
                    |this, i| drop(this.links.remove(i)),
                )
            })
            .collect();
        let add_file = self.add_button("task-add-file", cx, |this, _, cx| this.pick_files(cx));
        let add_subtask = self.add_button("task-add-subtask", cx, |this, window, cx| {
            this.adding_subtask = !this.adding_subtask;
            if this.adding_subtask {
                this.subtask.update(cx, |s, cx| s.focus(window, cx));
            }
            cx.notify();
        });
        let add_link = self.add_button("task-add-link", cx, |this, window, cx| {
            this.adding_link = !this.adding_link;
            if this.adding_link {
                let taken = this.links.iter().map(|(_, c)| c.key.clone()).collect();
                this.picker.update(cx, |p, cx| p.start(taken, window, cx));
            }
            cx.notify();
        });
        let subtask_box = self.adding_subtask.then(|| {
            h_flex()
                .gap_2()
                .child(
                    div()
                        .flex_1()
                        .child(Input::new(&self.subtask).small().disabled(self.busy)),
                )
                .child(
                    Button::new("new-subtask-add")
                        .outline()
                        .small()
                        .label(t(cx, "task-new-add"))
                        .disabled(self.busy)
                        .on_click(cx.listener(|this, _, w, cx| this.add_subtask(w, cx))),
                )
        });
        v_flex()
            .gap_3()
            // Enter in these boxes is theirs, not the dialog's.
            .on_action(|_: &Confirm, _, _| {})
            .child(section(
                t(cx, "task-description"),
                None,
                v_flex()
                    .gap_1()
                    .child(Textarea::new(&self.description).disabled(self.busy))
                    .child(small(t(cx, "task-description-help")))
                    .into_any_element(),
            ))
            .child(section(
                t(cx, "task-files"),
                add_file,
                v_flex().children(files).into_any_element(),
            ))
            .child(section(
                t(cx, "task-subtasks"),
                add_subtask,
                v_flex()
                    .children(subtasks)
                    .children(subtask_box)
                    .into_any_element(),
            ))
            .child(section(
                t(cx, "task-links"),
                add_link,
                v_flex()
                    .children(links)
                    .when(self.adding_link, |d| d.child(self.picker.clone()))
                    .into_any_element(),
            ))
    }
}

/// Says what did not get onto a card that was made.
fn missed_text(key: &str, missed: &[Missed], cx: &App) -> Option<String> {
    if missed.is_empty() {
        return None;
    }
    let list: Vec<String> = missed
        .iter()
        .map(|m| {
            let why = match &m.error {
                Some(e) => problem(e, cx),
                None => t(cx, "task-no-subtasks"),
            };
            format!("{}: {why}", m.what)
        })
        .collect();
    let args = [
        ("key", key.to_string().into()),
        ("list", list.join("\n").into()),
    ];
    Some(ta(cx, "task-new-missed", args))
}

impl Render for TaskForm {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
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
        // The title, the branch and the buttons stay in view.
        let height = (window.viewport_size().height - px(480.0)).max(px(160.0));
        let more = div()
            .relative()
            .child(
                div()
                    .id("task-more")
                    .max_h(height)
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    // Room for the focus ring and the scrollbar.
                    .px_1()
                    .pr_4()
                    .py_1()
                    .child(self.render_more(cx)),
            )
            .vertical_scrollbar(&self.scroll);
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
            .child(more)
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
