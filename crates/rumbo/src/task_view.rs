//! A Jira card in full, in a dialog: read it and change its title,
//! description, status, files, subtasks and links to other cards. Subtasks
//! and linked cards open in the same dialog, with a way back.
//!
//! Every change goes to Jira on its own when the person makes it; the title
//! and the description when they are saved. Closing with either unsaved
//! says so first.

use std::path::PathBuf;
use std::time::Duration;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::text::TextView;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, IconName, Sizable as _, WindowExt as _, h_flex,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use rumbo_core::account::AccountError;
use rumbo_core::jira::card::{CardDetail, LinkKind, Related};
use rumbo_core::jira::{Login, Stage, card_url};

use crate::board::stage_color;
use crate::jira_account::explain;
use crate::state::{t, ta};
use crate::task_delete::Done;

enum State {
    Loading,
    Ready(Box<CardDetail>),
    Failed(String),
}

/// What is being added below.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Adding {
    Nothing,
    Subtask,
    Link,
}

pub struct TaskView {
    login: Login,
    key: String,
    /// The cards gone through to get here.
    back: Vec<String>,
    state: State,
    title: Entity<InputState>,
    description: Entity<TextareaState>,
    /// The description is being edited.
    editing: bool,
    adding: Adding,
    subtask: Entity<InputState>,
    search: Entity<InputState>,
    kinds: Vec<LinkKind>,
    kind: usize,
    /// Cards found to link; `None` while they are searched.
    found: Option<Vec<Related>>,
    search_generation: u64,
    generation: u64,
    busy: bool,
    error: Option<String>,
    /// The person was told there are changes not saved.
    warned: bool,
    /// Reads the board or the section again.
    changed: Done,
    scroll: ScrollHandle,
    _subscriptions: Vec<Subscription>,
}

/// Opens a card. `changed` runs after each change made here.
pub fn open(login: Login, key: String, changed: Done, window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| TaskView::new(login, key, changed, window, cx));
    window.open_dialog(cx, move |dialog, window, cx| {
        let height = (window.viewport_size().height * 0.75).min(px(760.0));
        let on_cancel = view.clone();
        dialog
            .w(px(760.0))
            .title(view.read(cx).render_heading(&view, cx))
            .on_cancel(move |_, _, cx| on_cancel.update(cx, |v, cx| v.may_leave(cx)))
            .child(div().h(height).child(view.clone()))
    });
}

fn problem(e: &AccountError, cx: &App) -> String {
    match e {
        AccountError::Denied => t(cx, "task-not-allowed"),
        AccountError::Other(e) if e == "file too big" => t(cx, "task-file-too-big"),
        AccountError::Other(text) if text.starts_with("Jira: ") => text.clone(),
        AccountError::Store(text) => text.clone(),
        e => explain(e, cx),
    }
}

/// `1.4 MB`.
fn size_text(bytes: u64) -> String {
    match bytes {
        0..=1023 => format!("{bytes} B"),
        1024..=1_048_575 => format!("{} KB", bytes / 1024),
        _ => format!("{:.1} MB", bytes as f64 / 1_048_576.0),
    }
}

impl TaskView {
    fn new(
        login: Login,
        key: String,
        changed: Done,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let title = cx.new(|cx| InputState::new(window, cx));
        let description = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(6, 16)
                .placeholder(t(cx, "task-description-placeholder"))
        });
        let subtask =
            cx.new(|cx| InputState::new(window, cx).placeholder(t(cx, "task-subtask-placeholder")));
        let search =
            cx.new(|cx| InputState::new(window, cx).placeholder(t(cx, "task-link-placeholder")));
        let subscriptions = vec![
            cx.subscribe_in(
                &title,
                window,
                |this, _, e: &InputEvent, window, cx| match e {
                    InputEvent::PressEnter { .. } => this.save_title(window, cx),
                    InputEvent::Change => {
                        this.forget_warning();
                        cx.notify();
                    }
                    _ => {}
                },
            ),
            cx.subscribe_in(&description, window, |this, _, e: &InputEvent, _, cx| {
                if matches!(e, InputEvent::Change) && this.warned {
                    this.forget_warning();
                    cx.notify();
                }
            }),
            cx.subscribe_in(&subtask, window, |this, _, e: &InputEvent, window, cx| {
                if matches!(e, InputEvent::PressEnter { .. }) {
                    this.add_subtask(window, cx);
                }
            }),
            cx.subscribe_in(&search, window, |this, _, e: &InputEvent, _, cx| {
                if matches!(e, InputEvent::Change) {
                    this.find(cx);
                }
            }),
        ];
        let mut this = Self {
            login,
            key,
            back: Vec::new(),
            state: State::Loading,
            title,
            description,
            editing: false,
            adding: Adding::Nothing,
            subtask,
            search,
            kinds: Vec::new(),
            kind: 0,
            found: None,
            search_generation: 0,
            generation: 0,
            busy: false,
            error: None,
            warned: false,
            changed,
            scroll: ScrollHandle::new(),
            _subscriptions: subscriptions,
        };
        this.load(window, cx);
        this
    }

    fn detail(&self) -> Option<&CardDetail> {
        match &self.state {
            State::Ready(d) => Some(d),
            _ => None,
        }
    }

    fn title_changed(&self, cx: &App) -> bool {
        self.detail()
            .is_some_and(|d| self.title.read(cx).value().trim() != d.card.title.trim())
    }

    fn description_changed(&self, cx: &App) -> bool {
        self.editing
            && self.detail().and_then(|d| d.editable.as_deref())
                != Some(self.description.read(cx).value().trim())
    }

    /// Whether the card can be left: the first time with changes not saved
    /// it says so and stays.
    fn may_leave(&mut self, cx: &mut Context<Self>) -> bool {
        if self.warned || !(self.title_changed(cx) || self.description_changed(cx)) {
            return true;
        }
        self.warned = true;
        self.error = Some(t(cx, "task-unsaved"));
        cx.notify();
        false
    }

    /// Going on writing: the warning about closing no longer counts.
    fn forget_warning(&mut self) {
        if std::mem::take(&mut self.warned) {
            self.error = None;
        }
    }

    /// Reads the card. A title being changed stays as typed.
    fn load(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.generation += 1;
        let generation = self.generation;
        let (login, key) = (self.login.clone(), self.key.clone());
        let task = cx
            .background_executor()
            .spawn(async move { login.card_detail(&key) });
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            this.update_in(cx, |this, window, cx| {
                if this.generation != generation {
                    return;
                }
                match result {
                    Ok(detail) => {
                        if !this.title_changed(cx) {
                            let title = detail.card.title.clone();
                            this.title
                                .update(cx, |s, cx| s.set_value(title, window, cx));
                        }
                        this.state = State::Ready(Box::new(detail));
                    }
                    // What was read before stays on screen.
                    Err(e) if this.detail().is_some() => this.error = Some(problem(&e, cx)),
                    Err(e) => this.state = State::Failed(problem(&e, cx)),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Shows another card in place of this one.
    fn go_to(&mut self, key: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy || !self.may_leave(cx) {
            return;
        }
        self.key = key;
        self.state = State::Loading;
        self.editing = false;
        self.adding = Adding::Nothing;
        self.error = None;
        self.warned = false;
        self.scroll.set_offset(Point::default());
        self.load(window, cx);
        cx.notify();
    }

    fn open_related(&mut self, key: String, window: &mut Window, cx: &mut Context<Self>) {
        let from = self.key.clone();
        self.go_to(key.clone(), window, cx);
        if self.key == key {
            self.back.push(from);
        }
    }

    fn go_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(key) = self.back.last().cloned() {
            self.go_to(key.clone(), window, cx);
            if self.key == key {
                self.back.pop();
            }
        }
    }

    /// Asks Jira for a change; when it worked runs `done` and reads the
    /// card again.
    fn change<T: Send + 'static>(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        work: impl FnOnce(&Login, &str) -> Result<T, AccountError> + Send + 'static,
        done: impl FnOnce(&mut Self, T, &mut Window, &mut Context<Self>) + 'static,
    ) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.error = None;
        cx.notify();
        let (login, key) = (self.login.clone(), self.key.clone());
        let task = cx
            .background_executor()
            .spawn(async move { work(&login, &key) });
        // It tells the board even if the dialog was closed meanwhile.
        let changed = self.changed.clone();
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            let worked = result.is_ok();
            this.update_in(cx, |this, window, cx| {
                this.busy = false;
                match result {
                    Ok(v) => done(this, v, window, cx),
                    Err(e) => this.error = Some(problem(&e, cx)),
                }
                // Several files may have gone in before one failed.
                this.load(window, cx);
                cx.notify();
            })
            .ok();
            if worked {
                cx.update(|window, cx| changed(window, cx)).ok();
            }
        })
        .detach();
    }

    fn save_title(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let title = self.title.read(cx).value().trim().to_string();
        if !self.title_changed(cx) {
            return;
        }
        if title.is_empty() {
            self.error = Some(t(cx, "task-title-empty"));
            cx.notify();
            return;
        }
        let saved = title.clone();
        self.change(
            window,
            cx,
            move |login, key| login.set_title(key, &title),
            move |this, (), _, _| {
                if let State::Ready(d) = &mut this.state {
                    d.card.title = saved;
                }
            },
        );
    }

    fn edit_description(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(text) = self.detail().and_then(|d| d.editable.clone()) else {
            return;
        };
        self.description.update(cx, |s, cx| {
            s.set_value(text, window, cx);
            s.focus(window, cx);
        });
        self.editing = true;
        cx.notify();
    }

    fn save_description(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.description_changed(cx) {
            self.editing = false;
            cx.notify();
            return;
        }
        let text = self.description.read(cx).value().trim().to_string();
        let saved = text.clone();
        self.change(
            window,
            cx,
            move |login, key| login.set_description(key, &text),
            move |this, (), _, _| {
                this.editing = false;
                if let State::Ready(d) = &mut this.state {
                    d.description = saved.clone();
                    d.editable = Some(saved);
                }
            },
        );
    }

    fn pick_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: None,
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await {
                this.update_in(cx, |this, window, cx| this.attach(paths, window, cx))
                    .ok();
            }
        })
        .detach();
    }

    fn attach(&mut self, paths: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        if paths.is_empty() {
            return;
        }
        self.change(
            window,
            cx,
            move |login, key| paths.iter().try_for_each(|p| login.attach(key, p)),
            |_, (), _, _| {},
        );
    }

    fn start(&mut self, adding: Adding, window: &mut Window, cx: &mut Context<Self>) {
        if self.adding == adding {
            self.adding = Adding::Nothing;
            return cx.notify();
        }
        self.adding = adding;
        let input = match adding {
            Adding::Link => self.search.clone(),
            _ => self.subtask.clone(),
        };
        input.update(cx, |s, cx| {
            s.set_value("", window, cx);
            s.focus(window, cx);
        });
        if adding == Adding::Link {
            self.find(cx);
            if self.kinds.is_empty() {
                self.load_kinds(cx);
            }
        }
        cx.notify();
    }

    fn add_subtask(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let title = self.subtask.read(cx).value().trim().to_string();
        if title.is_empty() {
            return;
        }
        self.change(
            window,
            cx,
            move |login, key| login.add_subtask(key, &title),
            |this, made, window, cx| match made {
                // Ready for the next one.
                Some(_) => this.subtask.update(cx, |s, cx| s.set_value("", window, cx)),
                None => this.error = Some(t(cx, "task-no-subtasks")),
            },
        );
    }

    fn load_kinds(&mut self, cx: &mut Context<Self>) {
        let login = self.login.clone();
        let task = cx
            .background_executor()
            .spawn(async move { login.link_kinds() });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                match result {
                    Ok(kinds) => this.kinds = kinds,
                    Err(e) => this.error = Some(problem(&e, cx)),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Searches the cards to link, once typing stops for a moment.
    fn find(&mut self, cx: &mut Context<Self>) {
        self.search_generation += 1;
        let generation = self.search_generation;
        let words = self.search.read(cx).value().to_string();
        self.found = None;
        cx.notify();
        let login = self.login.clone();
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(300))
                .await;
            let current = this.read_with(cx, |this, _| this.search_generation == generation);
            if !current.unwrap_or(false) {
                return;
            }
            let result = cx
                .background_executor()
                .spawn(async move { login.find_cards(&words) })
                .await;
            this.update(cx, |this, cx| {
                if this.search_generation != generation {
                    return;
                }
                match result {
                    Ok(cards) => this.found = Some(cards),
                    Err(e) => {
                        this.found = Some(Vec::new());
                        this.error = Some(problem(&e, cx));
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn add_link(&mut self, other: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(kind) = self.kinds.get(self.kind).cloned() else {
            return;
        };
        self.change(
            window,
            cx,
            move |login, key| login.add_link(key, &kind, &other),
            |this, (), _, _| this.adding = Adding::Nothing,
        );
    }

    // Rendering.

    /// The dialog's title: the way back, the key and its page.
    fn render_heading(&self, view: &Entity<Self>, cx: &App) -> AnyElement {
        let url = card_url(&self.login.site, &self.key);
        let back = view.clone();
        h_flex()
            .gap_2()
            .when(!self.back.is_empty(), |d| {
                d.child(
                    Button::new("task-back")
                        .ghost()
                        .xsmall()
                        .icon(IconName::ArrowLeft)
                        .tooltip(t(cx, "gh-back"))
                        .on_click(move |_, window, cx| {
                            back.update(cx, |v, cx| v.go_back(window, cx))
                        }),
                )
            })
            .child(self.key.clone())
            .child(
                Button::new("task-page")
                    .ghost()
                    .xsmall()
                    .icon(Icon::new(crate::icons::BROWSER))
                    .tooltip(t(cx, "task-open"))
                    .on_click(move |_, _, cx| cx.open_url(&url)),
            )
            .into_any_element()
    }

    fn section(&self, title: String, action: Option<AnyElement>, body: AnyElement) -> Div {
        v_flex()
            .gap_1p5()
            .child(
                h_flex()
                    .h(px(24.0))
                    .justify_between()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title),
                    )
                    .children(action),
            )
            .child(body)
    }

    /// Another card in a list: opens here.
    fn related_row(
        &self,
        id: String,
        label: Option<String>,
        card: &Related,
        end: Option<AnyElement>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme();
        let (muted_fg, hover) = (theme.muted_foreground, theme.list_hover);
        let key = card.key.clone();
        h_flex()
            .id(SharedString::from(id))
            .px_2()
            .py_1()
            .gap_2()
            .rounded_md()
            .cursor_pointer()
            .hover(move |s| s.bg(hover))
            .on_click(
                cx.listener(move |this, _, window, cx| this.open_related(key.clone(), window, cx)),
            )
            .child(dot(card.stage, cx))
            .children(label.map(|l| div().flex_none().text_xs().text_color(muted_fg).child(l)))
            .child(
                div()
                    .flex_none()
                    .text_xs()
                    .text_color(muted_fg)
                    .child(card.key.clone()),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_sm()
                    .child(card.title.clone()),
            )
            .child(
                div()
                    .flex_none()
                    .text_xs()
                    .text_color(muted_fg)
                    .child(card.status.clone()),
            )
            .children(end)
            .into_any_element()
    }

    fn note(&self, id: &str, cx: &App) -> AnyElement {
        div()
            .text_sm()
            .text_color(cx.theme().muted_foreground)
            .child(t(cx, id))
            .into_any_element()
    }

    fn render_top(&self, d: &CardDetail, cx: &mut Context<Self>) -> AnyElement {
        let muted_fg = cx.theme().muted_foreground;
        let weak = cx.entity().downgrade();
        let (moves, current) = (d.moves.clone(), d.card.status_id.clone());
        let status = Button::new("task-status")
            .outline()
            .small()
            .label(d.card.status.clone())
            .dropdown_caret(true)
            .disabled(self.busy || moves.is_empty())
            .dropdown_menu(move |mut menu, _, _| {
                for m in moves.iter().filter(|m| m.status_id != current) {
                    let (weak, id) = (weak.clone(), m.id.clone());
                    menu = menu.item(PopupMenuItem::new(m.status.clone()).on_click(
                        move |_, window, cx| {
                            let id = id.clone();
                            weak.update(cx, |this, cx| {
                                this.change(
                                    window,
                                    cx,
                                    move |login, key| login.apply_move(key, &id),
                                    |_, (), _, _| {},
                                )
                            })
                            .ok();
                        },
                    ));
                }
                menu
            });
        let who = d
            .card
            .assignee
            .clone()
            .unwrap_or_else(|| t(cx, "task-unassigned"));
        v_flex()
            .gap_2()
            .children(d.parent.as_ref().map(|p| {
                let label = t(cx, "task-parent");
                self.related_row(format!("parent-{}", p.key), Some(label), p, None, cx)
            }))
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .child(Input::new(&self.title).disabled(self.busy)),
                    )
                    .when(self.title_changed(cx), |el| {
                        el.child(
                            Button::new("task-save-title")
                                .primary()
                                .small()
                                .label(t(cx, "task-save"))
                                .disabled(self.busy)
                                .on_click(cx.listener(|this, _, w, cx| this.save_title(w, cx))),
                        )
                    }),
            )
            .child(
                h_flex()
                    .gap_3()
                    .text_xs()
                    .text_color(muted_fg)
                    .child(status)
                    .child(d.card.kind.clone())
                    .child(who)
                    .children(d.card.priority.clone()),
            )
            .into_any_element()
    }

    fn render_description(&self, d: &CardDetail, cx: &mut Context<Self>) -> Div {
        let title = t(cx, "task-description");
        if self.editing {
            let body = v_flex()
                .gap_2()
                .child(Textarea::new(&self.description).disabled(self.busy))
                .child(
                    h_flex()
                        .gap_2()
                        .child(
                            Button::new("task-save-description")
                                .primary()
                                .small()
                                .label(t(cx, "task-save"))
                                .disabled(self.busy)
                                .on_click(
                                    cx.listener(|this, _, w, cx| this.save_description(w, cx)),
                                ),
                        )
                        .child(
                            Button::new("task-cancel-description")
                                .ghost()
                                .small()
                                .label(t(cx, "cancel"))
                                .disabled(self.busy)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.editing = false;
                                    this.error = None;
                                    cx.notify();
                                })),
                        )
                        .child(self.note("task-description-help", cx)),
                );
            return self.section(title, None, body.into_any_element());
        }
        let edit = d.editable.is_some().then(|| {
            Button::new("task-edit-description")
                .ghost()
                .xsmall()
                .icon(Icon::new(crate::icons::EDIT))
                .label(t(cx, "task-edit"))
                .on_click(cx.listener(|this, _, w, cx| this.edit_description(w, cx)))
                .into_any_element()
        });
        let text = if d.description.is_empty() {
            self.note("task-no-description", cx)
        } else {
            let id = SharedString::from(format!("task-text-{}", self.key));
            TextView::markdown(id, d.description.clone())
                .selectable(true)
                .text_sm()
                .into_any_element()
        };
        let body = v_flex()
            .gap_1p5()
            .child(text)
            .when(d.editable.is_none(), |el| {
                el.child(self.note("task-description-rich", cx))
            });
        self.section(title, edit, body.into_any_element())
    }

    fn add_button(
        &self,
        id: &'static str,
        label: &str,
        cx: &Context<Self>,
        run: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> Option<AnyElement> {
        Some(
            Button::new(id)
                .ghost()
                .xsmall()
                .icon(IconName::Plus)
                .label(t(cx, label))
                .disabled(self.busy)
                .on_click(cx.listener(move |this, _, window, cx| run(this, window, cx)))
                .into_any_element(),
        )
    }

    fn render_files(&self, d: &CardDetail, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme();
        let (muted_fg, hover) = (theme.muted_foreground, theme.list_hover);
        let add = self.add_button("task-add-file", "task-add-file", cx, |this, w, cx| {
            this.pick_files(w, cx)
        });
        let body = if d.files.is_empty() {
            self.note("task-no-files", cx)
        } else {
            v_flex()
                .children(d.files.iter().map(|f| {
                    let url = f.url(&self.login.site);
                    h_flex()
                        .id(SharedString::from(format!("file-{}", f.id)))
                        .px_2()
                        .py_1()
                        .gap_2()
                        .rounded_md()
                        .cursor_pointer()
                        .hover(move |s| s.bg(hover))
                        .on_click(move |_, _, cx| cx.open_url(&url))
                        .child(Icon::new(IconName::File).xsmall().text_color(muted_fg))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_sm()
                                .child(f.name.clone()),
                        )
                        .child(
                            div()
                                .flex_none()
                                .text_xs()
                                .text_color(muted_fg)
                                .child(size_text(f.size)),
                        )
                }))
                .into_any_element()
        };
        self.section(t(cx, "task-files"), add, body)
    }

    fn render_subtasks(&self, d: &CardDetail, cx: &mut Context<Self>) -> Div {
        let add = self.add_button("task-add-subtask", "task-add-subtask", cx, |this, w, cx| {
            this.start(Adding::Subtask, w, cx)
        });
        let rows: Vec<AnyElement> = d
            .subtasks
            .iter()
            .map(|s| self.related_row(format!("subtask-{}", s.key), None, s, None, cx))
            .collect();
        let adding = self.adding == Adding::Subtask;
        let body = v_flex()
            .when(rows.is_empty() && !adding, |el| {
                el.child(self.note("task-none", cx))
            })
            .children(rows)
            .when(adding, |el| {
                el.child(
                    h_flex()
                        .pt_1()
                        .gap_2()
                        .child(
                            div()
                                .flex_1()
                                .child(Input::new(&self.subtask).small().disabled(self.busy)),
                        )
                        .child(
                            Button::new("task-make-subtask")
                                .primary()
                                .small()
                                .label(t(cx, "task-create"))
                                .disabled(self.busy)
                                .on_click(cx.listener(|this, _, w, cx| this.add_subtask(w, cx))),
                        ),
                )
            });
        self.section(t(cx, "task-subtasks"), add, body.into_any_element())
    }

    fn render_links(&self, d: &CardDetail, cx: &mut Context<Self>) -> Div {
        let add = self.add_button("task-add-link", "task-add-link", cx, |this, w, cx| {
            this.start(Adding::Link, w, cx)
        });
        let rows: Vec<AnyElement> = d
            .links
            .iter()
            .map(|l| {
                let id = l.id.clone();
                let remove = Button::new(SharedString::from(format!("unlink-{}", l.id)))
                    .ghost()
                    .xsmall()
                    .icon(IconName::Close)
                    .tooltip(t(cx, "task-remove-link"))
                    .disabled(self.busy)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        let id = id.clone();
                        this.change(
                            window,
                            cx,
                            move |login, _| login.remove_link(&id),
                            |_, (), _, _| {},
                        )
                    }))
                    .into_any_element();
                self.related_row(
                    format!("link-{}", l.id),
                    Some(l.label.clone()),
                    &l.other,
                    Some(remove),
                    cx,
                )
            })
            .collect();
        let adding = self.adding == Adding::Link;
        let body = v_flex()
            .when(rows.is_empty() && !adding, |el| {
                el.child(self.note("task-none", cx))
            })
            .children(rows)
            .when(adding, |el| el.child(self.render_link_form(d, cx)));
        self.section(t(cx, "task-links"), add, body.into_any_element())
    }

    fn render_link_form(&self, d: &CardDetail, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let (muted_fg, hover, border) = (theme.muted_foreground, theme.list_hover, theme.border);
        let weak = cx.entity().downgrade();
        let labels: Vec<String> = self.kinds.iter().map(|k| k.label.clone()).collect();
        let chosen = self.kind;
        let kind = Button::new("task-link-kind")
            .outline()
            .small()
            .label(
                labels
                    .get(chosen)
                    .cloned()
                    .unwrap_or_else(|| t(cx, "task-loading")),
            )
            .dropdown_caret(true)
            .disabled(self.busy || labels.is_empty())
            .dropdown_menu(move |mut menu, _, _| {
                for (i, label) in labels.iter().enumerate() {
                    let weak = weak.clone();
                    menu = menu.item(
                        PopupMenuItem::new(label.clone())
                            .checked(i == chosen)
                            .on_click(move |_, _, cx| {
                                weak.update(cx, |this, cx| {
                                    this.kind = i;
                                    cx.notify();
                                })
                                .ok();
                            }),
                    );
                }
                menu
            });
        let found: Vec<AnyElement> = match &self.found {
            None => vec![crate::skeletons::lines(3)],
            Some(cards) => {
                let rows: Vec<AnyElement> = cards
                    .iter()
                    .filter(|c| c.key != d.card.key)
                    .map(|c| {
                        let key = c.key.clone();
                        h_flex()
                            .id(SharedString::from(format!("found-{}", c.key)))
                            .px_2()
                            .py_1()
                            .gap_2()
                            .rounded_md()
                            .cursor_pointer()
                            .hover(move |s| s.bg(hover))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.add_link(key.clone(), window, cx)
                            }))
                            .child(dot(c.stage, cx))
                            .child(
                                div()
                                    .flex_none()
                                    .text_xs()
                                    .text_color(muted_fg)
                                    .child(c.key.clone()),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_sm()
                                    .child(c.title.clone()),
                            )
                            .into_any_element()
                    })
                    .collect();
                if rows.is_empty() {
                    vec![self.note("task-link-none", cx)]
                } else {
                    rows
                }
            }
        };
        v_flex()
            .mt_1()
            .p_2()
            .gap_2()
            .rounded_md()
            .border_1()
            .border_color(border)
            .child(
                h_flex().gap_2().child(kind).child(
                    div()
                        .flex_1()
                        .child(Input::new(&self.search).small().disabled(self.busy)),
                ),
            )
            .child(v_flex().children(found))
            .into_any_element()
    }
}

fn dot(stage: Stage, cx: &App) -> impl IntoElement {
    let color = stage_color(stage, cx);
    div()
        .flex_none()
        .size(px(8.0))
        .rounded_full()
        .border_1()
        .border_color(color)
        .when(stage != Stage::ToDo, |d| d.bg(color))
}

impl Render for TaskView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let (danger, muted_fg) = (theme.danger, theme.muted_foreground);
        let body = match &self.state {
            State::Loading => crate::skeletons::lines(6),
            State::Failed(e) => div()
                .text_sm()
                .text_color(danger)
                .child(e.clone())
                .into_any_element(),
            State::Ready(d) => v_flex()
                .gap_5()
                .child(self.render_top(d, cx))
                .child(self.render_description(d, cx))
                .child(self.render_files(d, cx))
                .when(!d.is_subtask, |el| el.child(self.render_subtasks(d, cx)))
                .child(self.render_links(d, cx))
                .into_any_element(),
        };
        v_flex()
            .size_full()
            .gap_2()
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(
                        div()
                            .id("task-body")
                            .size_full()
                            .overflow_y_scroll()
                            .track_scroll(&self.scroll)
                            // Room for the focus ring and the scrollbar.
                            .px_1()
                            .pr_4()
                            .py_1()
                            .child(body),
                    )
                    .vertical_scrollbar(&self.scroll),
            )
            .when(self.busy, |d| {
                d.child(
                    div()
                        .flex_none()
                        .text_xs()
                        .text_color(muted_fg)
                        .child(t(cx, "task-saving")),
                )
            })
            .when_some(self.error.clone(), |d, e| {
                d.child(div().flex_none().text_sm().text_color(danger).child(e))
            })
    }
}

/// `2026-12-31` as people write it in the language in use.
pub fn day_text(day: &str, cx: &App) -> String {
    let mut parts = day.splitn(3, '-');
    match (parts.next(), parts.next(), parts.next()) {
        (Some(year), Some(month), Some(date)) => ta(
            cx,
            "task-day",
            [
                ("year", year.to_string().into()),
                ("month", month.to_string().into()),
                ("day", date.to_string().into()),
            ],
        ),
        _ => day.to_string(),
    }
}
