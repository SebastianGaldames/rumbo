//! Cloning a repository from an address, or creating a new one: a small
//! form in a dialog (address, where, folder name) that runs `git` in the
//! background and opens the repository when it is ready.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui_kit::component::button::Button;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Sizable as _, WindowExt as _, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use rumbo_core::setup::{self, TargetProblem};

use crate::github_picker::{GithubPicker, Picked};
use crate::ops::explain_error;
use crate::state::{display_path, settings, t, ta};
use crate::theme::base_blue;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Clone,
    Create,
}

type Done = Rc<dyn Fn(PathBuf, &mut Window, &mut App)>;

pub struct NewRepoForm {
    kind: Kind,
    /// The address to clone (cloning only).
    url: Option<Entity<InputState>>,
    /// Cloning: choosing from the person's GitHub repositories, made when
    /// that tab is first shown.
    picker: Option<Entity<GithubPicker>>,
    from_github: bool,
    /// The picker opens on "add an account".
    github_add: bool,
    name: Entity<InputState>,
    /// The folder the new repository goes in.
    parent: PathBuf,
    /// The name last filled in from the address; once the person types
    /// another, the address no longer changes it.
    auto_name: String,
    busy: bool,
    progress: Arc<Mutex<String>>,
    error: Option<String>,
    on_done: Done,
    _subscriptions: Vec<Subscription>,
}

/// Where new repositories go unless the person picks another folder: next
/// to the most recent one, else the home folder.
fn default_parent(cx: &App) -> PathBuf {
    settings(cx)
        .recent_repos
        .iter()
        .find_map(|r| r.parent().filter(|p| p.is_dir()).map(Path::to_path_buf))
        .or_else(|| {
            std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(Into::into)
        })
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Opens the form; `on_done` runs with the new repository's folder.
pub fn open(
    kind: Kind,
    window: &mut Window,
    cx: &mut App,
    on_done: impl Fn(PathBuf, &mut Window, &mut App) + 'static,
) {
    open_with(kind, false, window, cx, on_done);
}

/// Opens the clone form on its GitHub accounts: on "add an account" when
/// `add` is set, else on the last account used.
pub fn open_accounts(
    add: bool,
    window: &mut Window,
    cx: &mut App,
    on_done: impl Fn(PathBuf, &mut Window, &mut App) + 'static,
) {
    open_with(Kind::Clone, add, window, cx, on_done);
}

fn open_with(
    kind: Kind,
    github_add: bool,
    window: &mut Window,
    cx: &mut App,
    on_done: impl Fn(PathBuf, &mut Window, &mut App) + 'static,
) {
    let parent = default_parent(cx);
    let form =
        cx.new(|cx| NewRepoForm::new(kind, github_add, parent, Rc::new(on_done), window, cx));
    let (title, ok, busy_ok, cancel) = match kind {
        Kind::Clone => (
            t(cx, "clone-title"),
            t(cx, "clone-ok"),
            t(cx, "clone-busy"),
            t(cx, "cancel"),
        ),
        Kind::Create => (
            t(cx, "create-title"),
            t(cx, "create-ok"),
            t(cx, "create-busy"),
            t(cx, "cancel"),
        ),
    };
    let first = Cell::new(true);
    window.open_alert_dialog(cx, move |alert, window, cx| {
        if first.replace(false) && !form.read(cx).from_github {
            let f = form.read(cx);
            let input = f.url.clone().unwrap_or_else(|| f.name.clone());
            input.update(cx, |s, cx| s.focus(window, cx));
        }
        let busy = form.read(cx).busy;
        let form_ok = form.clone();
        let form_close = form.clone();
        alert
            .width(px(520.0))
            .title(SharedString::from(title.clone()))
            .child(form.clone())
            .confirm()
            // Git is running: the dialog stays until it finishes, so a
            // half-made folder never goes unexplained.
            .show_cancel(!busy)
            .keyboard(!busy)
            .close_button(!busy)
            .ok_text(if busy { busy_ok.clone() } else { ok.clone() })
            .cancel_text(cancel.clone())
            .on_ok(move |_, window, cx| {
                form_ok.update(cx, |f, cx| f.submit(window, cx));
                false
            })
            .on_close(move |_, _, cx| {
                // A sign-in waiting in the browser stops with the form.
                if let Some(p) = form_close.read(cx).picker.clone() {
                    p.update(cx, |p, _| p.stop());
                }
            })
    });
}

impl NewRepoForm {
    fn new(
        kind: Kind,
        github_add: bool,
        parent: PathBuf,
        on_done: Done,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let url = (kind == Kind::Clone).then(|| {
            cx.new(|cx| InputState::new(window, cx).placeholder(t(cx, "clone-url-placeholder")))
        });
        let name =
            cx.new(|cx| InputState::new(window, cx).placeholder(t(cx, "repo-name-placeholder")));
        let mut subscriptions = vec![cx.subscribe_in(
            &name,
            window,
            |this: &mut Self, _, event: &InputEvent, window, cx| match event {
                InputEvent::PressEnter { .. } => this.submit(window, cx),
                InputEvent::Change if this.error.take().is_some() => cx.notify(),
                _ => {}
            },
        )];
        if let Some(url) = &url {
            subscriptions.push(cx.subscribe_in(
                url,
                window,
                |this: &mut Self, url, event: &InputEvent, window, cx| match event {
                    InputEvent::PressEnter { .. } => this.submit(window, cx),
                    InputEvent::Change => {
                        this.error = None;
                        let typed = this.name.read(cx).value().to_string();
                        if typed == this.auto_name {
                            let guess =
                                setup::folder_name(&url.read(cx).value()).unwrap_or_default();
                            if guess != typed {
                                this.auto_name = guess.clone();
                                this.name.update(cx, |s, cx| s.set_value(guess, window, cx));
                            }
                        }
                        cx.notify();
                    }
                    _ => {}
                },
            ));
        }
        let mut this = Self {
            kind,
            url,
            picker: None,
            from_github: false,
            github_add,
            name,
            parent,
            auto_name: String::new(),
            busy: false,
            progress: Arc::new(Mutex::new(String::new())),
            error: None,
            on_done,
            _subscriptions: subscriptions,
        };
        if kind == Kind::Clone {
            this.show_github(true, window, cx);
        }
        this
    }

    /// Switches between "From GitHub" and "Address".
    fn show_github(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.from_github = on;
        self.error = None;
        if on && self.picker.is_none() {
            let add = self.github_add;
            let picker = cx.new(|cx| GithubPicker::new(add, window, cx));
            let sub = cx.subscribe_in(
                &picker,
                window,
                |this: &mut Self, _, p: &Picked, window, cx| {
                    this.error = None;
                    // A new pick replaces a name filled in from an earlier one.
                    let typed = this.name.read(cx).value().to_string();
                    if typed == this.auto_name {
                        this.auto_name = p.name.clone();
                        let name = p.name.clone();
                        this.name.update(cx, |s, cx| s.set_value(name, window, cx));
                    }
                    if let Some(url) = &this.url {
                        let value = p.url.clone();
                        url.update(cx, |s, cx| s.set_value(value, window, cx));
                    }
                    cx.notify();
                },
            );
            self._subscriptions.push(sub);
            self.picker = Some(picker);
        }
        cx.notify();
    }

    fn pick_parent(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: None,
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(p) = paths.into_iter().next()
            {
                this.update(cx, |this, cx| {
                    this.parent = p;
                    this.error = None;
                    cx.notify();
                })
                .ok();
            }
        })
        .detach();
    }

    fn target_problem(&self, problem: TargetProblem, name: &str, cx: &App) -> String {
        let id = match problem {
            TargetProblem::InvalidName => "repo-name-invalid",
            TargetProblem::NoParent => "repo-parent-missing",
            TargetProblem::NotEmpty => "repo-folder-not-empty",
            TargetProblem::AlreadyRepo => "repo-already-repo",
        };
        ta(cx, id, [("name", name.to_string().into())])
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let url = self
            .url
            .as_ref()
            .map(|u| u.read(cx).value().trim().to_string());
        let name = self.name.read(cx).value().trim().to_string();
        // Enter in the token field also reaches the dialog's button: while
        // not connected there is nothing to clone yet.
        let connected = self
            .picker
            .as_ref()
            .is_some_and(|p| p.read(cx).is_connected());
        if self.from_github && !connected {
            return;
        }
        if url.as_deref() == Some("") {
            self.error = Some(t(
                cx,
                if self.from_github {
                    "gh-pick-one"
                } else {
                    "clone-url-empty"
                },
            ));
            cx.notify();
            return;
        }
        let check = match self.kind {
            Kind::Clone => setup::check_clone_target(&self.parent, &name),
            Kind::Create => setup::check_init_target(&self.parent, &name),
        };
        if let Err(problem) = check {
            self.error = Some(self.target_problem(problem, &name, cx));
            cx.notify();
            return;
        }

        self.busy = true;
        self.error = None;
        if let Ok(mut p) = self.progress.lock() {
            p.clear();
        }
        cx.notify();
        // Redraw while git reports progress.
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(200))
                    .await;
                let going = this
                    .update_in(cx, |this, window, cx| {
                        cx.notify();
                        window.refresh();
                        this.busy
                    })
                    .unwrap_or(false);
                if !going {
                    break;
                }
            }
        })
        .detach();

        let parent = self.parent.clone();
        let progress = self.progress.clone();
        let task = cx.background_executor().spawn(async move {
            match url {
                Some(url) => setup::clone(&url, &parent, &name, &move |line: &str| {
                    if let Ok(mut p) = progress.lock() {
                        *p = line.to_string();
                    }
                }),
                None => setup::init(&parent, &name),
            }
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            this.update_in(cx, |this, window, cx| {
                this.busy = false;
                match result {
                    Ok(path) => {
                        window.close_dialog(cx);
                        (this.on_done.clone())(path, window, cx);
                    }
                    Err(e) => {
                        // The generic text points at `git remote -v`, which
                        // means nothing before the repository exists.
                        let not_found = rumbo_core::problem::of(&e)
                            == rumbo_core::problem::Problem::RemoteNotFound;
                        this.error = Some(if not_found {
                            t(cx, "clone-not-found")
                        } else {
                            explain_error(&e, cx)
                        });
                        cx.notify();
                        window.refresh();
                    }
                }
            })
            .ok();
        })
        .detach();
    }
}

impl Render for NewRepoForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let (muted_fg, danger, border) = (theme.muted_foreground, theme.danger, theme.border);
        let dark = theme.is_dark();
        let busy = self.busy;
        let label = |id: &str| div().text_xs().text_color(muted_fg).child(t(cx, id));
        let progress = self.progress.lock().map(|p| p.clone()).unwrap_or_default();
        let typed = self.name.read(cx).value().trim().to_string();
        let where_to = (!typed.is_empty()).then(|| self.parent.join(&typed));
        v_flex()
            .gap_3()
            .pt_1()
            .when(self.kind == Kind::Clone, |d| {
                let from_github = self.from_github;
                d.child(
                    TabBar::new("clone-mode")
                        .segmented()
                        .small()
                        .selected_index(if from_github { 0 } else { 1 })
                        .on_click(cx.listener(|this, ix: &usize, window, cx| {
                            if !this.busy {
                                this.show_github(*ix == 0, window, cx);
                            }
                        }))
                        .child(Tab::new().label(t(cx, "clone-from-github")))
                        .child(Tab::new().label(t(cx, "clone-from-address"))),
                )
            })
            .when_some(
                self.picker.clone().filter(|_| self.from_github),
                |d, picker| d.child(picker),
            )
            .when_some(self.url.clone().filter(|_| !self.from_github), |d, url| {
                d.child(
                    v_flex()
                        .gap_1()
                        .child(label("clone-url"))
                        .child(Input::new(&url).disabled(busy)),
                )
            })
            .child(
                v_flex().gap_1().child(label("repo-parent")).child(
                    h_flex()
                        .gap_2()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .px_2()
                                .py_1()
                                .rounded_md()
                                .border_1()
                                .border_color(border)
                                .text_sm()
                                .truncate()
                                .child(display_path(&self.parent)),
                        )
                        .child(
                            Button::new("repo-parent-pick")
                                .small()
                                .outline()
                                .label(t(cx, "repo-parent-change"))
                                .disabled(busy)
                                .on_click(
                                    cx.listener(|this, _, window, cx| this.pick_parent(window, cx)),
                                ),
                        ),
                ),
            )
            .child(
                v_flex()
                    .gap_1()
                    .child(label("repo-name"))
                    .child(Input::new(&self.name).disabled(busy)),
            )
            .when_some(where_to, |d, path| {
                d.child(div().text_xs().text_color(muted_fg).truncate().child(ta(
                    cx,
                    "repo-will-be",
                    [("path", display_path(&path).into())],
                )))
            })
            .when(busy && self.kind == Kind::Clone, |d| {
                d.child(
                    h_flex()
                        .gap_2()
                        .text_xs()
                        .text_color(muted_fg)
                        .child(Spinner::new().xsmall().color(base_blue(dark)))
                        .child(div().min_w_0().truncate().child(if progress.is_empty() {
                            t(cx, "clone-starting")
                        } else {
                            progress
                        })),
                )
            })
            .when_some(self.error.clone(), |d, e| {
                d.child(div().text_sm().text_color(danger).child(e))
            })
    }
}
