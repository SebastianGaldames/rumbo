//! Cloning a repository from an address, or creating a new one: a small
//! form in a dialog (address, where, folder name) that runs `git` in the
//! background and opens the repository when it is ready.

use std::cell::Cell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::dialog::DialogFooter;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, IconName, Sizable as _, WindowExt as _, h_flex,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use rumbo_core::account::{self, Account, AccountError, NewRepo, Owner};
use rumbo_core::setup::{self, TargetProblem};

use crate::github_picker::{GithubPicker, Picked, github_connection};
use crate::ops::explain_error;
use crate::state::{display_path, settings, t, ta};
use crate::theme::base_blue;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Clone,
    Create,
}

type Done = Rc<dyn Fn(PathBuf, &mut Window, &mut App)>;

/// Creating: where on GitHub the new repository goes too.
struct GithubTarget {
    /// The connected accounts; `None` while looking.
    accounts: Option<Vec<Account>>,
    /// Organizations of each account, by account id, as they arrive.
    orgs: HashMap<String, Vec<String>>,
    /// The chosen account's id.
    account: Option<String>,
    owner: Owner,
    private: bool,
}

impl GithubTarget {
    fn chosen(&self) -> Option<&Account> {
        let id = self.account.as_deref()?;
        self.accounts.as_ref()?.iter().find(|a| a.id() == id)
    }
}

/// Why creating failed: git, or GitHub.
enum Failure {
    Git(rumbo_core::Error),
    GitHub(AccountError),
    /// Made on GitHub, but the folder could not be made here.
    LocalAfterGitHub(rumbo_core::Error, String),
}

pub struct NewRepoForm {
    kind: Kind,
    /// The address to clone (cloning only).
    url: Option<Entity<InputState>>,
    /// Cloning: choosing from the person's GitHub repositories, made when
    /// that tab is first shown.
    picker: Option<Entity<GithubPicker>>,
    from_github: bool,
    /// The repository chosen there: its address and its name. What was
    /// typed in "From an address" is apart.
    picked: Option<(String, String)>,
    /// The picker opens on "add an account".
    github_add: bool,
    name: Entity<InputState>,
    /// Creating: also make the repository on GitHub.
    on_github: bool,
    github: Option<GithubTarget>,
    /// Creating on GitHub: an optional description.
    description: Entity<InputState>,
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
    let width = if kind == Kind::Clone { 820.0 } else { 560.0 };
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
    crate::glass::open_alert(window, cx, move |alert, window, cx| {
        if first.replace(false) && !form.read(cx).from_github {
            let f = form.read(cx);
            let input = f.url.clone().unwrap_or_else(|| f.name.clone());
            input.update(cx, |s, cx| s.focus(window, cx));
        }
        let busy = form.read(cx).busy;
        let ready = form.read(cx).ready(cx);
        let form_ok = form.clone();
        let form_go = form.clone();
        let form_cancel = form.clone();
        // Its own buttons, so the main one waits until there is something
        // to do.
        let footer = DialogFooter::new()
            .when(!busy, |d| {
                d.child(
                    Button::new("repo-cancel")
                        .outline()
                        .label(cancel.clone())
                        .on_click(move |_, window, cx| {
                            form_cancel.update(cx, |f, cx| f.stop_sign_in(cx));
                            window.close_dialog(cx);
                        }),
                )
            })
            .child(
                Button::new("repo-go")
                    .primary()
                    .label(if busy { busy_ok.clone() } else { ok.clone() })
                    .loading(busy)
                    .disabled(busy || !ready)
                    .on_click(move |_, window, cx| {
                        form_go.update(cx, |f, cx| f.submit(window, cx));
                    }),
            );
        let form_close = form.clone();
        alert
            .width(px(width))
            .title(SharedString::from(title.clone()))
            .child(form.clone())
            .confirm()
            // Git is running: the dialog stays until it finishes, so a
            // half-made folder never goes unexplained.
            .footer(footer)
            .keyboard(!busy)
            .close_button(!busy)
            .on_ok(move |_, window, cx| {
                form_ok.update(cx, |f, cx| f.submit(window, cx));
                false
            })
            .on_close(move |_, _, cx| {
                form_close.update(cx, |f, cx| f.stop_sign_in(cx));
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
        let description = cx.new(|cx| {
            InputState::new(window, cx).placeholder(t(cx, "create-description-placeholder"))
        });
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
                        let guess = setup::folder_name(&url.read(cx).value()).unwrap_or_default();
                        this.fill_name(guess, window, cx);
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
            picked: None,
            github_add,
            name,
            on_github: false,
            github: None,
            description,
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

    /// A sign-in waiting in the browser stops with the form.
    fn stop_sign_in(&self, cx: &mut App) {
        if let Some(p) = self.picker.clone() {
            p.update(cx, |p, _| p.stop());
        }
    }

    /// Cloning from GitHub with no account to show yet: connecting one is
    /// all there is to do.
    fn connecting(&self, cx: &App) -> bool {
        self.from_github
            && !self
                .picker
                .as_ref()
                .is_some_and(|p| p.read(cx).is_connected())
    }

    /// Whether everything needed to clone or create is filled in.
    fn ready(&self, cx: &App) -> bool {
        let github = !self.on_github || self.github.as_ref().is_some_and(|g| g.chosen().is_some());
        !self.name.read(cx).value().trim().is_empty()
            && self.address(cx).is_none_or(|a| !a.is_empty())
            && !self.connecting(cx)
            && github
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
                    this.picked = Some((p.url.clone(), p.name.clone()));
                    this.fill_name(p.name.clone(), window, cx);
                    cx.notify();
                },
            );
            self._subscriptions.push(sub);
            // Connecting or leaving an account changes the rest of the form.
            self._subscriptions
                .push(cx.observe(&picker, |_, _, cx| cx.notify()));
            self.picker = Some(picker);
        }
        // The name follows the side being shown.
        let guess = if on {
            self.picked.as_ref().map(|(_, name)| name.clone())
        } else {
            self.address(cx).and_then(|a| setup::folder_name(&a))
        };
        self.fill_name(guess.unwrap_or_default(), window, cx);
        cx.notify();
    }

    /// Fills in the folder name, unless the person typed another.
    fn fill_name(&mut self, name: String, window: &mut Window, cx: &mut Context<Self>) {
        let typed = self.name.read(cx).value().to_string();
        if typed == self.auto_name && typed != name {
            self.auto_name = name.clone();
            self.name.update(cx, |s, cx| s.set_value(name, window, cx));
        }
    }

    /// Cloning: the address of the side being shown, empty while there is
    /// none. `None` when creating.
    fn address(&self, cx: &App) -> Option<String> {
        let typed = self.url.as_ref()?;
        Some(if self.from_github {
            self.picked
                .as_ref()
                .map(|(url, _)| url.clone())
                .unwrap_or_default()
        } else {
            typed.read(cx).value().trim().to_string()
        })
    }

    /// Creating: switches between "only here" and "also on GitHub"; the
    /// first time, looks for the connected accounts and their
    /// organizations.
    fn show_create_on_github(&mut self, on: bool, cx: &mut Context<Self>) {
        self.on_github = on;
        self.error = None;
        if on && self.github.is_none() {
            self.github = Some(GithubTarget {
                accounts: None,
                orgs: HashMap::new(),
                account: None,
                owner: Owner::Me,
                private: true,
            });
            let task = github_connection(cx);
            cx.spawn(async move |this, cx| {
                let connection = task.await;
                this.update(cx, |this, cx| {
                    let last = settings(cx).github_last.clone();
                    let chosen = connection.preferred(last.as_deref()).map(Account::id);
                    for a in &connection.accounts {
                        let (a, id) = (a.clone(), a.id());
                        let task = cx
                            .background_executor()
                            .spawn(async move { account::orgs(&a).unwrap_or_default() });
                        cx.spawn(async move |this, cx| {
                            let orgs = task.await;
                            this.update(cx, |this, cx| {
                                if let Some(g) = &mut this.github {
                                    g.orgs.insert(id, orgs);
                                    cx.notify();
                                }
                            })
                            .ok();
                        })
                        .detach();
                    }
                    if let Some(g) = &mut this.github {
                        g.accounts = Some(connection.accounts);
                        g.account = chosen;
                    }
                    cx.notify();
                })
                .ok();
            })
            .detach();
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
        let url = self.address(cx);
        let name = self.name.read(cx).value().trim().to_string();
        // Enter in the token field also reaches the dialog: while not
        // connected there is nothing to clone yet.
        if self.connecting(cx) {
            return;
        }
        // Creating on GitHub: the account and owner it goes to.
        let on_github = match (&self.github, self.kind == Kind::Create && self.on_github) {
            (_, false) => None,
            (Some(g), true) => match g.chosen() {
                Some(a) => Some((a.clone(), g.owner.clone(), g.private)),
                None => return,
            },
            (None, true) => return,
        };
        let description = self.description.read(cx).value().trim().to_string();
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
        let logins = settings(cx).github_accounts.clone();
        let task = cx.background_executor().spawn(async move {
            match (url, on_github) {
                (Some(url), _) => {
                    setup::clone(&url, &logins, &parent, &name, &move |line: &str| {
                        if let Ok(mut p) = progress.lock() {
                            *p = line.to_string();
                        }
                    })
                    .map_err(Failure::Git)
                }
                (None, None) => setup::init(&parent, &name).map_err(Failure::Git),
                // GitHub first: a name already taken there leaves nothing
                // half made here.
                (None, Some((account, owner, private))) => {
                    let new = NewRepo {
                        name: name.clone(),
                        description,
                        private,
                    };
                    let made =
                        account::create_repo(&account, &owner, &new).map_err(Failure::GitHub)?;
                    let path = setup::init(&parent, &name)
                        .map_err(|e| Failure::LocalAfterGitHub(e, made.full_name.clone()))?;
                    setup::add_origin(&path, &made.clone_url)
                        .map_err(|e| Failure::LocalAfterGitHub(e, made.full_name.clone()))?;
                    Ok(path)
                }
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
                    Err(Failure::Git(e)) => {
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
                    Err(Failure::GitHub(e)) => {
                        this.error = Some(crate::github_picker::explain(&e, cx));
                        cx.notify();
                        window.refresh();
                    }
                    Err(Failure::LocalAfterGitHub(e, full_name)) => {
                        this.error = Some(ta(
                            cx,
                            "create-local-failed",
                            [
                                ("repo", full_name.into()),
                                ("error", explain_error(&e, cx).into()),
                            ],
                        ));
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

impl NewRepoForm {
    /// Creating on GitHub: whose it is (an account or one of its
    /// organizations), private or public, and a description.
    fn render_github_target(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let muted_fg = theme.muted_foreground;
        let label = |id: &str| div().text_xs().text_color(muted_fg).child(t(cx, id));
        let Some(g) = &self.github else {
            return div().into_any_element();
        };
        let Some(accounts) = &g.accounts else {
            return crate::skeletons::list(2);
        };
        if accounts.is_empty() {
            return v_flex()
                .gap_2()
                .child(
                    div()
                        .text_sm()
                        .text_color(muted_fg)
                        .child(t(cx, "create-github-none")),
                )
                .child(
                    h_flex().child(
                        Button::new("create-connect")
                            .small()
                            .primary()
                            .label(t(cx, "gh-connect"))
                            .on_click(|_, window, cx| {
                                window.close_dialog(cx);
                                window.dispatch_action(
                                    Box::new(crate::actions::ManageGithubAccounts),
                                    cx,
                                );
                            }),
                    ),
                )
                .into_any_element();
        }
        let current = g.chosen().map(|a| a.login.clone()).unwrap_or_default();
        let owner_label = match &g.owner {
            Owner::Org(o) => o.clone(),
            _ => current.clone(),
        };
        // Every account, each followed by its organizations.
        let mut choices: Vec<(String, Owner, String, bool)> = Vec::new();
        for a in accounts {
            let id = a.id();
            let picked = g.account.as_deref() == Some(id.as_str());
            choices.push((
                id.clone(),
                Owner::Me,
                ta(
                    cx,
                    "create-owner-personal",
                    [("login", a.login.clone().into())],
                ),
                picked && g.owner == Owner::Me,
            ));
            for org in g.orgs.get(&id).into_iter().flatten() {
                let o = Owner::Org(org.clone());
                choices.push((
                    id.clone(),
                    o.clone(),
                    format!("{org}  ·  {}", a.login),
                    picked && g.owner == o,
                ));
            }
        }
        let weak = cx.entity().downgrade();
        let owner_menu = Button::new("create-owner")
            .small()
            .outline()
            .label(owner_label)
            .dropdown_caret(true)
            .disabled(self.busy)
            .dropdown_menu(move |mut menu, _, _| {
                for (id, owner, text, checked) in &choices {
                    let (id, owner, weak) = (id.clone(), owner.clone(), weak.clone());
                    menu = menu.item(PopupMenuItem::new(text.clone()).checked(*checked).on_click(
                        move |_, _, cx| {
                            weak.update(cx, |this, cx| {
                                if let Some(g) = &mut this.github {
                                    g.account = Some(id.clone());
                                    g.owner = owner.clone();
                                }
                                cx.notify();
                            })
                            .ok();
                        },
                    ));
                }
                menu
            });
        let private = g.private;
        v_flex()
            .gap_3()
            .child(
                h_flex()
                    .gap_3()
                    .items_start()
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_1()
                            .child(label("create-owner"))
                            .child(h_flex().child(owner_menu)),
                    )
                    .child(
                        v_flex().gap_1().child(label("create-visibility")).child(
                            TabBar::new("create-visibility")
                                .segmented()
                                .small()
                                .selected_index(if private { 0 } else { 1 })
                                .on_click(cx.listener(|this, ix: &usize, _, cx| {
                                    if let Some(g) = &mut this.github
                                        && !this.busy
                                    {
                                        g.private = *ix == 0;
                                        cx.notify();
                                    }
                                }))
                                .child(Tab::new().label(t(cx, "create-private")))
                                .child(Tab::new().label(t(cx, "create-public"))),
                        ),
                    ),
            )
            .child(
                v_flex()
                    .gap_1()
                    .child(label("create-description"))
                    .child(Input::new(&self.description).disabled(self.busy)),
            )
            .into_any_element()
    }
}

impl Render for NewRepoForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let github_target =
            (self.kind == Kind::Create && self.on_github).then(|| self.render_github_target(cx));
        let theme = cx.theme();
        let (muted_fg, danger, border, radius) = (
            theme.muted_foreground,
            theme.danger,
            theme.border,
            theme.radius,
        );
        let dark = theme.is_dark();
        let busy = self.busy;
        let label = |id: &str| div().text_xs().text_color(muted_fg).child(t(cx, id));
        let progress = self.progress.lock().map(|p| p.clone()).unwrap_or_default();
        let typed = self.name.read(cx).value().trim().to_string();
        let connecting = self.connecting(cx);
        let address_missing = self.address(cx).is_some_and(|a| a.is_empty());
        // Where it will be, or what is still missing.
        let summary = if address_missing {
            let id = if self.from_github {
                "gh-pick-one"
            } else {
                "clone-url-empty"
            };
            t(cx, id)
        } else if typed.is_empty() {
            t(cx, "repo-name-missing")
        } else {
            let path = display_path(&self.parent.join(&typed));
            ta(cx, "repo-will-be", [("path", path.into())])
        };
        // A row of its own keeps a segmented bar as wide as its options.
        let modes = match self.kind {
            Kind::Clone => TabBar::new("clone-mode")
                .segmented()
                .selected_index(if self.from_github { 0 } else { 1 })
                .on_click(cx.listener(|this, ix: &usize, window, cx| {
                    if !this.busy {
                        this.show_github(*ix == 0, window, cx);
                    }
                }))
                .child(Tab::new().label(t(cx, "clone-from-github")))
                .child(Tab::new().label(t(cx, "clone-from-address"))),
            Kind::Create => TabBar::new("create-mode")
                .segmented()
                .selected_index(if self.on_github { 1 } else { 0 })
                .on_click(cx.listener(|this, ix: &usize, _, cx| {
                    if !this.busy {
                        this.show_create_on_github(*ix == 1, cx);
                    }
                }))
                .child(Tab::new().label(t(cx, "create-only-here")))
                .child(Tab::new().label(t(cx, "create-on-github"))),
        };
        // Which folder, and its name inside it: one line, like a path.
        let destination = h_flex()
            .gap_3()
            .items_end()
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .child(label("repo-parent"))
                    .child(
                        h_flex()
                            .h_8()
                            .pl_2()
                            .pr_1()
                            .gap_2()
                            .rounded(radius)
                            .border_1()
                            .border_color(border)
                            .child(
                                Icon::new(IconName::Folder)
                                    .small()
                                    .flex_none()
                                    .text_color(muted_fg),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_sm()
                                    .truncate()
                                    .child(display_path(&self.parent)),
                            )
                            .child(
                                Button::new("repo-parent-pick")
                                    .xsmall()
                                    .ghost()
                                    .label(t(cx, "repo-parent-change"))
                                    .disabled(busy)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.pick_parent(window, cx)
                                    })),
                            ),
                    ),
            )
            .child(
                v_flex()
                    .flex_none()
                    .w(relative(0.38))
                    .gap_1()
                    .child(label("repo-name"))
                    .child(Input::new(&self.name).disabled(busy)),
            );
        v_flex()
            .gap_4()
            .pt_1()
            .child(h_flex().child(modes))
            .when_some(
                self.picker.clone().filter(|_| self.from_github),
                |d, picker| d.child(picker),
            )
            .children(github_target)
            .when_some(self.url.clone().filter(|_| !self.from_github), |d, url| {
                d.child(
                    v_flex()
                        .gap_1()
                        .child(label("clone-url"))
                        .child(Input::new(&url).disabled(busy)),
                )
            })
            .when(!connecting, |d| {
                d.child(
                    v_flex().gap_2().child(destination).child(
                        // One line that says how it goes: its place does
                        // not move while cloning.
                        h_flex()
                            .gap_2()
                            .text_xs()
                            .text_color(muted_fg)
                            .when(busy, |d| {
                                d.child(Spinner::new().xsmall().color(base_blue(dark)))
                            })
                            .child(div().min_w_0().truncate().child(
                                if !busy || self.kind == Kind::Create {
                                    summary
                                } else if progress.is_empty() {
                                    t(cx, "clone-starting")
                                } else {
                                    progress
                                },
                            )),
                    ),
                )
            })
            .when_some(self.error.clone(), |d, e| {
                d.child(div().text_sm().text_color(danger).child(e))
            })
    }
}
