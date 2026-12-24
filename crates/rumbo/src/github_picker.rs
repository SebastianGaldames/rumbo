//! "From GitHub" in the clone form: the connected GitHub accounts (adding
//! one through `gh`, the browser or a token, and removing Rumbo's own), and
//! picking one of the chosen account's repositories or of its
//! organizations.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, IconName, Sizable as _, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use rumbo_core::account::{self, Account, AccountError, Connection, Owner, RepoInfo, Via};

use crate::repo_view::account_menu::Connected;
use crate::state::{i18n, settings, t, ta, update_settings};
use crate::theme::base_blue;

/// A repository was chosen: its clone address and its name.
pub struct Picked {
    pub url: String,
    pub name: String,
}

impl EventEmitter<Picked> for GithubPicker {}

enum Phase {
    Checking,
    /// Adding an account: the only screen when none is connected.
    Add,
    /// Waiting for the person to allow access in the browser.
    Waiting {
        code: Arc<Mutex<Option<String>>>,
        url: String,
        cancel: Arc<AtomicBool>,
        /// The code was copied and GitHub opened, once it arrived.
        sent: bool,
    },
    Connected {
        account: Account,
        /// `None` while loading.
        orgs: Option<Vec<String>>,
        owner: Owner,
        /// `None` while loading.
        repos: Option<Result<Vec<RepoInfo>, String>>,
    },
}

/// Which account to show once the connection is known.
enum Select {
    /// The last one used, else the first.
    Last,
    Id(String),
    /// One that was not among these ids (just added through `gh`).
    NewSince(Vec<String>),
}

pub struct GithubPicker {
    phase: Phase,
    /// Who is connected, once known.
    connection: Option<Connection>,
    /// Open on "add an account" even when one is connected.
    add_first: bool,
    /// Only the accounts (the accounts page): no repository list, so
    /// nothing is asked of GitHub's API.
    manage: bool,
    token: Entity<InputState>,
    filter: Entity<InputState>,
    selected: Option<String>,
    error: Option<String>,
    /// A plain explanation, not an error (how to remove a `gh` login).
    note: Option<String>,
    busy: bool,
    _subscriptions: Vec<Subscription>,
}

pub fn explain(error: &AccountError, cx: &App) -> String {
    match error {
        AccountError::Unauthorized => t(cx, "gh-error-unauthorized"),
        AccountError::NameTaken => t(cx, "gh-error-name-taken"),
        AccountError::Network(_) => t(cx, "gh-error-network"),
        AccountError::Denied => t(cx, "gh-error-denied"),
        AccountError::Store(e) => ta(cx, "gh-error-store", [("error", e.clone().into())]),
        AccountError::Other(e) => e.lines().last().unwrap_or_default().to_string(),
    }
}

/// Who is connected to GitHub, found in the background. Moves the single
/// token kept by older versions to the new layout (once) and adds its login
/// to the settings.
pub fn github_connection(cx: &mut App) -> Task<Connection> {
    let logins = settings(cx).github_accounts.clone();
    let task = cx.background_executor().spawn(async move {
        let moved = account::migrate_old_token();
        let mut logins = logins;
        if let Some(login) = &moved
            && !logins.iter().any(|l| l.eq_ignore_ascii_case(login))
        {
            logins.push(login.clone());
        }
        (account::connection(&logins), moved)
    });
    cx.spawn(async move |cx| {
        let (connection, moved) = task.await;
        if let Some(login) = moved {
            cx.update(|cx| update_settings(cx, |s| s.add_github_account(&login)));
        }
        connection
    })
}

/// How an account reaches GitHub, in words.
fn via_label(account: &Account, cx: &App) -> String {
    match account.via {
        Via::Gh => t(cx, "gh-via-gh"),
        Via::Token(_) => t(cx, "gh-via-token"),
    }
}

impl GithubPicker {
    /// `add_first` opens on "add an account" even when one is connected.
    pub fn new(add_first: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let token = cx.new(|cx| {
            InputState::new(window, cx)
                .masked(true)
                .placeholder(t(cx, "gh-token-placeholder"))
        });
        let filter = cx.new(|cx| InputState::new(window, cx).placeholder(t(cx, "gh-filter")));
        let subscriptions = vec![
            cx.subscribe_in(
                &token,
                window,
                |this: &mut Self, _, e: &InputEvent, w, cx| {
                    if let InputEvent::PressEnter { .. } = e {
                        this.use_token(w, cx);
                    }
                },
            ),
            cx.subscribe(&filter, |_, _, e: &InputEvent, cx| {
                if let InputEvent::Change = e {
                    cx.notify();
                }
            }),
        ];
        let mut this = Self {
            phase: Phase::Checking,
            connection: None,
            add_first,
            manage: false,
            token,
            filter,
            selected: None,
            error: None,
            note: None,
            busy: false,
            _subscriptions: subscriptions,
        };
        this.check(Select::Last, cx);
        this
    }

    /// The accounts page: every connected account, to use, add or remove.
    pub fn manage(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut this = Self::new(false, window, cx);
        this.manage = true;
        this
    }

    fn account_ids(&self) -> Vec<String> {
        self.connection
            .as_ref()
            .map(|c| c.accounts.iter().map(Account::id).collect())
            .unwrap_or_default()
    }

    /// Looks for `gh` logins and stored tokens, then shows `select`.
    fn check(&mut self, select: Select, cx: &mut Context<Self>) {
        self.phase = Phase::Checking;
        let task = github_connection(cx);
        cx.spawn(async move |this, cx| {
            let c = task.await;
            this.update(cx, |this, cx| this.checked(c, select, cx)).ok();
        })
        .detach();
        cx.notify();
    }

    fn checked(&mut self, c: Connection, select: Select, cx: &mut Context<Self>) {
        // For the open repositories: who can commit in them may be another.
        let now = Connected(c.accounts.iter().map(Account::id).collect());
        if cx.try_global::<Connected>() != Some(&now) {
            cx.set_global(now);
        }
        let last = settings(cx).github_last.clone();
        let chosen = match &select {
            Select::Id(id) => c.find(id).cloned(),
            Select::NewSince(old) => c.accounts.iter().find(|a| !old.contains(&a.id())).cloned(),
            Select::Last => None,
        }
        .or_else(|| c.preferred(last.as_deref()).cloned());
        self.connection = Some(c);
        let add = std::mem::take(&mut self.add_first);
        match chosen {
            Some(a) if !add => self.use_account(a, cx),
            _ => {
                self.phase = Phase::Add;
                cx.notify();
            }
        }
    }

    /// Switches to another account, from the menu.
    fn switch_to(&mut self, account: Account, cx: &mut Context<Self>) {
        self.error = None;
        self.note = None;
        self.use_account(account, cx);
    }

    /// Shows `account`'s repositories and remembers it as the last used.
    fn use_account(&mut self, account: Account, cx: &mut Context<Self>) {
        let id = account.id();
        if settings(cx).github_last.as_deref() != Some(id.as_str()) {
            update_settings(cx, |s| s.github_last = Some(id));
        }
        self.phase = Phase::Connected {
            account: account.clone(),
            orgs: None,
            owner: Owner::Me,
            repos: None,
        };
        if self.manage {
            cx.notify();
            return;
        }
        let a = account.clone();
        let task = cx
            .background_executor()
            .spawn(async move { account::orgs(&a) });
        cx.spawn(async move |this, cx| {
            let orgs = task.await.unwrap_or_default();
            this.update(cx, |this, cx| {
                if let Phase::Connected {
                    orgs: o,
                    account: current,
                    ..
                } = &mut this.phase
                    && *current == account
                {
                    *o = Some(orgs);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
        self.load(Owner::Me, cx);
    }

    fn load(&mut self, owner: Owner, cx: &mut Context<Self>) {
        let Phase::Connected {
            account,
            owner: o,
            repos,
            ..
        } = &mut self.phase
        else {
            return;
        };
        *o = owner.clone();
        *repos = None;
        self.selected = None;
        let a = account.clone();
        let task = cx
            .background_executor()
            .spawn(async move { account::repos(&a, &owner) });
        let asked = account.clone();
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                // Another account was chosen meanwhile.
                if !matches!(&this.phase, Phase::Connected { account, .. } if *account == asked) {
                    return;
                }
                let unauthorized = matches!(result, Err(AccountError::Unauthorized));
                let text = result.map_err(|e| explain(&e, cx));
                if let Phase::Connected { repos, .. } = &mut this.phase {
                    *repos = Some(text);
                }
                // A revoked token: forget it and offer the other accounts.
                if unauthorized && asked.is_token() {
                    let _ = account::forget_token(&asked.login);
                    update_settings(cx, |s| s.remove_github_account(&asked.login));
                    this.check(Select::Last, cx);
                    this.error = Some(t(cx, "gh-error-unauthorized"));
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Waits on a sign-in in the browser, redrawing as the code arrives.
    fn wait_in_browser(
        &mut self,
        url: String,
        code: Arc<Mutex<Option<String>>>,
        cancel: Arc<AtomicBool>,
        cx: &mut Context<Self>,
    ) {
        self.error = None;
        self.note = None;
        self.phase = Phase::Waiting {
            code,
            url,
            cancel,
            sent: false,
        };
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(250))
                    .await;
                let going = this
                    .update(cx, |this, cx| {
                        // As soon as the code is known: copy it and open
                        // GitHub's page, so the person only has to paste.
                        if let Phase::Waiting {
                            code, url, sent, ..
                        } = &mut this.phase
                            && !*sent
                            && let Some(c) = code.lock().ok().and_then(|c| c.clone())
                        {
                            *sent = true;
                            cx.write_to_clipboard(ClipboardItem::new_string(c));
                            cx.open_url(url);
                        }
                        cx.notify();
                        matches!(this.phase, Phase::Waiting { .. })
                    })
                    .unwrap_or(false);
                if !going {
                    break;
                }
            }
        })
        .detach();
        cx.notify();
    }

    /// Signs `gh` in (adding a login to it), then shows the new account.
    fn login_with_gh(&mut self, cx: &mut Context<Self>) {
        let before = self.account_ids();
        let code = Arc::new(Mutex::new(None));
        let cancel = Arc::new(AtomicBool::new(false));
        self.wait_in_browser(
            "https://github.com/login/device".into(),
            code.clone(),
            cancel.clone(),
            cx,
        );
        let task = cx.background_executor().spawn(async move {
            let report = |c: String| {
                if let Ok(mut slot) = code.lock() {
                    *slot = Some(c);
                }
            };
            account::gh_login(&cancel, &report)
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| match result {
                Ok(()) => this.check(Select::NewSince(before), cx),
                Err(e) if e == "cancelled" => this.check(Select::Last, cx),
                Err(e) => {
                    this.check(Select::Last, cx);
                    this.error = Some(e.lines().last().unwrap_or_default().to_string());
                }
            })
            .ok();
        })
        .detach();
    }

    /// A token was kept: list its login and show it. An account already
    /// connected through `gh` stays as it was, and the token is not kept.
    fn token_added(&mut self, account: Account, cx: &mut Context<Self>) {
        if let Some(gh) = self
            .connection
            .as_ref()
            .and_then(|c| c.full_gh_login(&account.login))
            .cloned()
        {
            let _ = account::forget_token(&account.login);
            self.note = Some(ta(
                cx,
                "gh-already-gh",
                [("login", gh.login.clone().into())],
            ));
            self.check(Select::Id(gh.id()), cx);
            return;
        }
        let id = account.id();
        update_settings(cx, |s| {
            s.add_github_account(&account.login);
            s.github_last = Some(id.clone());
        });
        self.check(Select::Id(id), cx);
    }

    fn login_in_browser(&mut self, cx: &mut Context<Self>) {
        self.busy = true;
        self.error = None;
        cx.notify();
        let task = cx
            .background_executor()
            .spawn(async move { account::device_start() });
        cx.spawn(async move |this, cx| {
            let start = task.await;
            this.update(cx, |this, cx| {
                this.busy = false;
                let device = match start {
                    Ok(d) => d,
                    Err(e) => {
                        this.error = Some(explain(&e, cx));
                        cx.notify();
                        return;
                    }
                };
                let code = Arc::new(Mutex::new(Some(device.user_code.clone())));
                let cancel = Arc::new(AtomicBool::new(false));
                this.wait_in_browser(device.verification_uri.clone(), code, cancel.clone(), cx);
                let task = cx
                    .background_executor()
                    .spawn(async move { account::device_wait(&device, &cancel) });
                cx.spawn(async move |this, cx| {
                    let result = task.await;
                    this.update(cx, |this, cx| match result {
                        Ok(a) => this.token_added(a, cx),
                        Err(e) => {
                            this.check(Select::Last, cx);
                            this.error = Some(explain(&e, cx));
                        }
                    })
                    .ok();
                })
                .detach();
            })
            .ok();
        })
        .detach();
    }

    fn use_token(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let token = self.token.read(cx).value().trim().to_string();
        if token.is_empty() || self.busy {
            return;
        }
        self.busy = true;
        self.error = None;
        cx.notify();
        let task = cx
            .background_executor()
            .spawn(async move { account::save_token(&token) });
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            this.update_in(cx, |this, window, cx| {
                this.busy = false;
                match result {
                    Ok(a) => {
                        this.token.update(cx, |s, cx| s.set_value("", window, cx));
                        this.token_added(a, cx);
                    }
                    // A token pasted just now: it is wrong, not revoked.
                    Err(AccountError::Unauthorized) => {
                        this.error = Some(t(cx, "gh-error-token-invalid"));
                        cx.notify();
                    }
                    Err(e) => {
                        this.error = Some(explain(&e, cx));
                        cx.notify();
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    fn cancel_wait(&mut self, cx: &mut Context<Self>) {
        if let Phase::Waiting { cancel, .. } = &self.phase {
            cancel.store(true, Ordering::Relaxed);
        }
        cx.notify();
    }

    /// Removes an account Rumbo keeps a token for. A `gh` login is `gh`'s:
    /// say how to remove it there instead.
    fn remove(&mut self, account: &Account, cx: &mut Context<Self>) {
        if !account.is_token() {
            self.note = Some(ta(
                cx,
                "gh-remove-gh",
                [("login", account.login.clone().into())],
            ));
            cx.notify();
            return;
        }
        match account::forget_token(&account.login) {
            Ok(()) => {
                update_settings(cx, |s| s.remove_github_account(&account.login));
                self.check(Select::Last, cx);
            }
            Err(e) => {
                self.error = Some(explain(&e, cx));
                cx.notify();
            }
        }
    }

    /// Opens "add an account".
    fn show_add(&mut self, cx: &mut Context<Self>) {
        self.error = None;
        self.note = None;
        self.phase = Phase::Add;
        cx.notify();
    }

    /// Leaves "add an account" for the last account used.
    fn back(&mut self, cx: &mut Context<Self>) {
        let last = settings(cx).github_last.clone();
        let account = self
            .connection
            .as_ref()
            .and_then(|c| c.preferred(last.as_deref()).cloned());
        if let Some(a) = account {
            self.switch_to(a, cx);
        }
    }

    /// Whether the list is showing (so a repository can be chosen).
    pub fn is_connected(&self) -> bool {
        matches!(self.phase, Phase::Connected { .. })
    }

    /// Stops a sign-in in progress (the form is closing).
    pub fn stop(&mut self) {
        if let Phase::Waiting { cancel, .. } = &self.phase {
            cancel.store(true, Ordering::Relaxed);
        }
    }

    /// Adding an account, three ways in order: `gh` (its own sign-in in the
    /// browser; the login stays in `gh`), GitHub's sign-in in the browser
    /// for Rumbo itself (the token goes to the system credential store), or
    /// a pasted token.
    fn render_add(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let (muted_fg, border, fg) = (theme.muted_foreground, theme.border, theme.foreground);
        let dark = theme.is_dark();
        let browser = account::CLIENT_ID.is_some();
        let gh_installed = self.connection.as_ref().is_some_and(|c| c.gh_installed);
        let has_accounts = self
            .connection
            .as_ref()
            .is_some_and(|c| !c.accounts.is_empty());
        let has_gh_login = self
            .connection
            .as_ref()
            .is_some_and(|c| c.accounts.iter().any(|a| a.via == Via::Gh));
        let way = |n: usize, icon: Icon, title: String, body: String| {
            h_flex()
                .items_start()
                .gap_3()
                .p_3()
                .rounded_md()
                .border_1()
                .border_color(border)
                .child(
                    h_flex()
                        .flex_none()
                        .size(px(28.0))
                        .justify_center()
                        .rounded_full()
                        .bg(base_blue(dark).opacity(0.12))
                        .child(icon.small().text_color(base_blue(dark))),
                )
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap_1()
                        .child(
                            h_flex()
                                .gap_1p5()
                                .text_sm()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(fg)
                                .child(div().text_color(muted_fg).child(format!("{n}.")))
                                .child(title),
                        )
                        .child(div().text_xs().text_color(muted_fg).child(body)),
                )
        };
        // 1. The browser with a code, through `gh` (the way that always
        // works when `gh` is installed). 2. The browser without `gh`, only
        // when Rumbo has an OAuth App client ID. Then a token.
        let gh_way = way(
            1,
            Icon::new(crate::icons::BROWSER),
            t(cx, "gh-way-gh"),
            t(
                cx,
                if gh_installed {
                    "gh-way-gh-why"
                } else {
                    "gh-no-gh"
                },
            ),
        )
        .child(
            Button::new("gh-connect-gh")
                .small()
                .primary()
                .label(t(cx, "gh-way-gh-go"))
                .tooltip(t(
                    cx,
                    if has_gh_login {
                        "gh-add-gh-tip"
                    } else {
                        "gh-connect-gh-tip"
                    },
                ))
                .disabled(!gh_installed)
                .on_click(cx.listener(|this, _, _, cx| this.login_with_gh(cx))),
        );
        let browser_way = way(
            2,
            Icon::new(crate::icons::BROWSER),
            t(cx, "gh-way-browser"),
            t(
                cx,
                if browser {
                    "gh-way-browser-why"
                } else {
                    "gh-way-browser-off"
                },
            ),
        )
        .child(
            Button::new("gh-connect-browser")
                .small()
                .when(!gh_installed, |b| b.primary())
                .when(gh_installed, |b| b.outline())
                .label(t(cx, "gh-way-browser-go"))
                .tooltip(t(cx, "gh-connect-browser-tip"))
                .disabled(self.busy || !browser)
                .on_click(cx.listener(|this, _, _, cx| this.login_in_browser(cx))),
        );
        let token_way = way(
            if browser { 3 } else { 2 },
            Icon::new(crate::icons::TOKEN),
            t(cx, "gh-way-token"),
            t(cx, "gh-token-note"),
        );
        let token_field = v_flex()
            .gap_1()
            .pl(px(40.0))
            .child(
                h_flex()
                    .gap_2()
                    .child(div().flex_1().child(Input::new(&self.token).mask_toggle()))
                    .child(
                        Button::new("gh-token-use")
                            .small()
                            .outline()
                            .label(t(cx, "gh-token-use"))
                            .disabled(self.busy)
                            .on_click(cx.listener(|this, _, w, cx| this.use_token(w, cx))),
                    ),
            )
            .child(
                div()
                    .id("gh-token-create")
                    .text_xs()
                    .text_color(base_blue(dark))
                    .cursor_pointer()
                    .child(t(cx, "gh-token-create"))
                    .on_click(|_, _, cx| cx.open_url(account::TOKEN_URL)),
            );
        v_flex()
            .gap_2()
            .when(has_accounts, |d| {
                d.child(
                    h_flex()
                        .gap_2()
                        .child(
                            Button::new("gh-back")
                                .xsmall()
                                .ghost()
                                .icon(IconName::ArrowLeft)
                                .label(t(cx, "gh-back"))
                                .on_click(cx.listener(|this, _, _, cx| this.back(cx))),
                        )
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::MEDIUM)
                                .child(t(cx, "gh-add-title")),
                        ),
                )
            })
            .child(div().text_sm().text_color(muted_fg).pb_1().child(t(
                cx,
                if has_accounts {
                    "gh-add-why"
                } else {
                    "gh-connect-why"
                },
            )))
            .child(gh_way)
            .when(browser, |d| d.child(browser_way))
            .child(token_way.flex_wrap().child(token_field.w_full()))
            .into_any_element()
    }

    fn render_waiting(
        &self,
        code: Option<String>,
        url: String,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme();
        let (muted_fg, border) = (theme.muted_foreground, theme.border);
        let dark = theme.is_dark();
        let ready = code.is_some();
        let copy = code.clone();
        v_flex()
            .gap_3()
            .items_center()
            .py_2()
            .child(div().text_sm().text_center().child(t(
                cx,
                if ready {
                    "gh-waiting-steps"
                } else {
                    "gh-waiting-code"
                },
            )))
            .child(
                div()
                    .px_4()
                    .py_2()
                    .rounded_md()
                    .border_1()
                    .border_color(border)
                    .text_2xl()
                    .font_weight(FontWeight::BOLD)
                    .font_family(cx.theme().mono_font_family.clone())
                    .child(code.unwrap_or_else(|| "····-····".into())),
            )
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        Button::new("gh-copy-code")
                            .small()
                            .outline()
                            .label(t(cx, "gh-copy-code"))
                            .disabled(!ready)
                            .on_click(move |_, _, cx| {
                                if let Some(code) = &copy {
                                    cx.write_to_clipboard(ClipboardItem::new_string(code.clone()));
                                }
                            }),
                    )
                    .child(
                        Button::new("gh-open")
                            .small()
                            .outline()
                            .label(t(cx, "gh-open-github"))
                            .disabled(!ready)
                            .on_click(move |_, _, cx| cx.open_url(&url)),
                    )
                    .child(
                        Button::new("gh-cancel")
                            .small()
                            .ghost()
                            .label(t(cx, "cancel"))
                            .on_click(cx.listener(|this, _, _, cx| this.cancel_wait(cx))),
                    ),
            )
            .child(
                h_flex()
                    .gap_2()
                    .text_xs()
                    .text_color(muted_fg)
                    .child(Spinner::new().xsmall().color(base_blue(dark)))
                    .child(t(cx, "gh-waiting")),
            )
            .into_any_element()
    }

    /// Every connected account in a list: the one in use is marked, the
    /// others can be used; each can sign in again or be removed.
    fn render_manage(&self, cx: &mut Context<Self>) -> AnyElement {
        let Phase::Connected {
            account: current, ..
        } = &self.phase
        else {
            return div().into_any_element();
        };
        let theme = cx.theme();
        let (muted_fg, border, fg) = (theme.muted_foreground, theme.border, theme.foreground);
        let dark = theme.is_dark();
        let accounts = self
            .connection
            .as_ref()
            .map(|c| c.accounts.clone())
            .unwrap_or_default();
        let rows = accounts.into_iter().enumerate().map(|(i, a)| {
            let in_use = a.id() == current.id();
            let (using, removing) = (a.clone(), a.clone());
            h_flex()
                .id(("gh-account-row", i))
                .px_3()
                .py_2()
                .gap_3()
                .when(i > 0, |d| d.border_t_1().border_color(border))
                .child(
                    Icon::new(IconName::CircleUser)
                        .size_5()
                        .text_color(if in_use { base_blue(dark) } else { muted_fg }),
                )
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .child(
                            h_flex()
                                .gap_2()
                                .child(
                                    div()
                                        .text_sm()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(fg)
                                        .child(a.login.clone()),
                                )
                                .when(in_use, |d| {
                                    d.child(
                                        div()
                                            .px_1p5()
                                            .rounded_sm()
                                            .text_xs()
                                            .text_color(base_blue(dark))
                                            .bg(base_blue(dark).opacity(0.12))
                                            .child(t(cx, "accounts-in-use")),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(muted_fg)
                                .child(via_label(&a, cx)),
                        ),
                )
                .when(!in_use, |d| {
                    d.child(
                        Button::new(("gh-use", i))
                            .xsmall()
                            .outline()
                            .label(t(cx, "accounts-use"))
                            .tooltip(t(cx, "accounts-use-tip"))
                            .on_click(
                                cx.listener(move |this, _, _, cx| {
                                    this.switch_to(using.clone(), cx)
                                }),
                            ),
                    )
                })
                .when(a.via == Via::Gh && a.active && !a.limited, |d| {
                    d.child(
                        Button::new(("gh-relogin", i))
                            .xsmall()
                            .ghost()
                            .label(t(cx, "gh-login-again"))
                            .tooltip(t(cx, "gh-login-again-tip"))
                            .on_click(cx.listener(|this, _, _, cx| this.login_with_gh(cx))),
                    )
                })
                .child(
                    Button::new(("gh-remove", i))
                        .xsmall()
                        .ghost()
                        .label(t(
                            cx,
                            if a.is_token() {
                                "gh-disconnect"
                            } else {
                                "gh-remove"
                            },
                        ))
                        .tooltip(t(
                            cx,
                            if a.is_token() {
                                "gh-disconnect-tip"
                            } else {
                                "gh-remove-tip"
                            },
                        ))
                        .on_click(cx.listener(move |this, _, _, cx| this.remove(&removing, cx))),
                )
        });
        let limited = current.limited.then(|| {
            v_flex()
                .gap_2()
                .p_2()
                .rounded_md()
                .bg(cx.theme().warning.opacity(0.12))
                .child(div().text_xs().text_color(fg).child(t(cx, "gh-limited")))
                .child(
                    h_flex().child(
                        Button::new("gh-relogin-limited")
                            .small()
                            .primary()
                            .label(t(cx, "gh-login"))
                            .on_click(cx.listener(|this, _, _, cx| this.login_with_gh(cx))),
                    ),
                )
        });
        v_flex()
            .gap_3()
            .child(
                div()
                    .text_sm()
                    .text_color(muted_fg)
                    .child(t(cx, "accounts-why")),
            )
            .child(
                v_flex()
                    .rounded_md()
                    .border_1()
                    .border_color(border)
                    .children(rows),
            )
            .children(limited)
            .child(
                h_flex().child(
                    Button::new("gh-add")
                        .small()
                        .outline()
                        .icon(IconName::Plus)
                        .label(t(cx, "gh-add-account"))
                        .on_click(cx.listener(|this, _, _, cx| this.show_add(cx))),
                ),
            )
            .into_any_element()
    }

    /// Two columns: on the left whose repositories to show (the accounts,
    /// then the chosen account's own and shared ones, then its
    /// organizations); on the right a filter and the repositories.
    fn render_connected(&self, height: Pixels, cx: &mut Context<Self>) -> AnyElement {
        let Phase::Connected {
            account,
            orgs,
            owner,
            repos,
        } = &self.phase
        else {
            return div().into_any_element();
        };
        let theme = cx.theme();
        let (muted_fg, border, hover, fg, sidebar) = (
            theme.muted_foreground,
            theme.border,
            theme.list_hover,
            theme.foreground,
            theme.sidebar,
        );
        let dark = theme.is_dark();
        let selected_bg = base_blue(dark).opacity(0.15);
        let accent = base_blue(dark);

        let heading = |text: String| {
            h_flex()
                .h_6()
                .px_2()
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(muted_fg)
                .child(div().flex_1().min_w_0().truncate().child(text))
        };
        let item = |id: ElementId, icon: Icon, label: String, selected: bool| {
            h_flex()
                .id(id)
                .px_2()
                .py_1()
                .gap_2()
                .rounded_md()
                .text_sm()
                .text_color(fg)
                .cursor_pointer()
                .when(selected, |d| {
                    d.bg(selected_bg).font_weight(FontWeight::MEDIUM)
                })
                .when(!selected, |d| d.hover(move |s| s.bg(hover)))
                .child(
                    icon.xsmall()
                        .text_color(if selected { accent } else { muted_fg }),
                )
                .child(div().flex_1().min_w_0().truncate().child(label))
        };

        // Accounts. The one in use has a check, not the blue of the chosen
        // list below: two blue rows looked like two choices of one kind.
        let accounts = self
            .connection
            .as_ref()
            .map(|c| c.accounts.clone())
            .unwrap_or_default();
        let account_rows: Vec<AnyElement> = accounts
            .into_iter()
            .enumerate()
            .map(|(i, a)| {
                let selected = a.id() == account.id();
                let via = match a.via {
                    Via::Gh => "gh",
                    Via::Token(_) => "token",
                };
                item(
                    ("gh-acc", i).into(),
                    Icon::new(if selected {
                        IconName::Check
                    } else {
                        IconName::CircleUser
                    }),
                    a.login.clone(),
                    false,
                )
                .child(
                    div()
                        .flex_none()
                        .px_1()
                        .rounded_sm()
                        .text_xs()
                        .text_color(muted_fg)
                        .bg(border.opacity(0.5))
                        .child(via),
                )
                .when(!selected, |d| {
                    d.on_click(cx.listener(move |this, _, _, cx| this.switch_to(a.clone(), cx)))
                })
                .into_any_element()
            })
            .collect();
        let add_account = Button::new("gh-acc-add")
            .xsmall()
            .ghost()
            .icon(IconName::Plus)
            .tooltip(t(cx, "gh-add-account"))
            .on_click(cx.listener(|this, _, _, cx| this.show_add(cx)));

        // The chosen account's repositories.
        let mine = item(
            "gh-own-me".into(),
            Icon::new(IconName::Folder),
            t(cx, "gh-owner-mine"),
            *owner == Owner::Me,
        )
        .on_click(cx.listener(|this, _, _, cx| this.load(Owner::Me, cx)));
        let shared = item(
            "gh-own-shared".into(),
            Icon::new(crate::icons::SHARED),
            t(cx, "gh-owner-shared"),
            *owner == Owner::Shared,
        )
        .on_click(cx.listener(|this, _, _, cx| this.load(Owner::Shared, cx)));

        // Its organizations.
        let org_rows: AnyElement = match orgs {
            None => v_flex()
                .gap_2()
                .px_2()
                .py_1()
                .child(crate::skeletons::bar(110.0))
                .child(crate::skeletons::bar(80.0))
                .into_any_element(),
            Some(list) if list.is_empty() => div()
                .px_2()
                .py_1()
                .text_xs()
                .text_color(muted_fg)
                .child(t(cx, "gh-no-orgs"))
                .into_any_element(),
            Some(list) => v_flex()
                .gap_0p5()
                .children(list.iter().enumerate().map(|(i, org)| {
                    let o = Owner::Org(org.clone());
                    let selected = *owner == o;
                    item(
                        ("gh-org", i).into(),
                        Icon::new(crate::icons::ORG),
                        org.clone(),
                        selected,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| this.load(o.clone(), cx)))
                }))
                .into_any_element(),
        };

        let side = v_flex()
            .id("gh-side")
            .flex_none()
            .w(px(232.0))
            .h_full()
            .p_2()
            .gap_3()
            .border_r_1()
            .border_color(border)
            .bg(sidebar)
            .overflow_y_scroll()
            .child(
                v_flex()
                    .flex_none()
                    .gap_0p5()
                    .child(heading(t(cx, "gh-side-accounts")).child(add_account))
                    .children(account_rows),
            )
            .child(
                v_flex()
                    .flex_none()
                    .gap_0p5()
                    .child(heading(t(cx, "gh-side-repos")))
                    .child(mine)
                    .child(shared),
            )
            .child(
                v_flex()
                    .flex_none()
                    .gap_0p5()
                    .child(heading(t(cx, "gh-side-orgs")))
                    .child(org_rows),
            );

        // A fine-grained `gh` token hides organizations: say why and offer
        // the browser sign-in, which gives `gh` a full login.
        let limited = account.limited.then(|| {
            v_flex()
                .gap_2()
                .p_2()
                .rounded_md()
                .bg(cx.theme().warning.opacity(0.12))
                .child(div().text_xs().text_color(fg).child(t(cx, "gh-limited")))
                .child(
                    h_flex().child(
                        Button::new("gh-relogin-limited")
                            .small()
                            .primary()
                            .label(t(cx, "gh-login"))
                            .on_click(cx.listener(|this, _, _, cx| this.login_with_gh(cx))),
                    ),
                )
        });
        let filter = self.filter.read(cx).value().to_lowercase();
        let list: AnyElement = match repos {
            None => crate::skeletons::list(8),
            Some(Err(e)) => div()
                .p_3()
                .text_sm()
                .text_color(cx.theme().danger)
                .child(e.clone())
                .into_any_element(),
            Some(Ok(repos)) => {
                let shown: Vec<&RepoInfo> = repos
                    .iter()
                    .filter(|r| {
                        filter.is_empty()
                            || r.full_name.to_lowercase().contains(&filter)
                            || r.description.to_lowercase().contains(&filter)
                    })
                    .collect();
                if shown.is_empty() {
                    div()
                        .p_3()
                        .text_sm()
                        .text_color(muted_fg)
                        .child(t(
                            cx,
                            if repos.is_empty() {
                                "gh-no-repos"
                            } else {
                                "gh-no-match"
                            },
                        ))
                        .into_any_element()
                } else {
                    let i18n = i18n(cx);
                    // The owner is plain from the column for the person's
                    // own and an organization's; shared ones show it.
                    let full = *owner == Owner::Shared;
                    let rows =
                        shown.into_iter().enumerate().map(|(i, r)| {
                            let selected = self.selected.as_deref() == Some(r.full_name.as_str());
                            let picked = (r.full_name.clone(), r.clone_url.clone(), r.name.clone());
                            // One line each, all as tall: name, description, age.
                            h_flex()
                                .id(("gh-repo", i))
                                .h_8()
                                .px_2()
                                .gap_2()
                                .rounded_md()
                                .cursor_pointer()
                                .when(selected, |d| d.bg(selected_bg))
                                .when(!selected, |d| d.hover(move |s| s.bg(hover)))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.selected = Some(picked.0.clone());
                                    cx.emit(Picked {
                                        url: picked.1.clone(),
                                        name: picked.2.clone(),
                                    });
                                    cx.notify();
                                }))
                                .child(
                                    Icon::new(if r.private {
                                        crate::icons::PRIVATE
                                    } else {
                                        crate::icons::BROWSER
                                    })
                                    .xsmall()
                                    .flex_none()
                                    .text_color(if selected { accent } else { muted_fg }),
                                )
                                .child(
                                    div()
                                        .flex_none()
                                        .max_w(relative(0.6))
                                        .truncate()
                                        .text_sm()
                                        .text_color(fg)
                                        .when(selected, |d| d.font_weight(FontWeight::MEDIUM))
                                        .child(if full {
                                            r.full_name.clone()
                                        } else {
                                            r.name.clone()
                                        }),
                                )
                                .when(r.archived, |d| {
                                    d.child(
                                        div()
                                            .flex_none()
                                            .px_1()
                                            .rounded_sm()
                                            .text_xs()
                                            .text_color(muted_fg)
                                            .bg(border.opacity(0.5))
                                            .child(t(cx, "gh-archived")),
                                    )
                                })
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .text_xs()
                                        .text_color(muted_fg)
                                        .child(r.description.clone()),
                                )
                                .when_some(r.pushed, |d, p| {
                                    d.child(
                                        div()
                                            .flex_none()
                                            .text_xs()
                                            .text_color(muted_fg)
                                            .child(i18n.ago(p)),
                                    )
                                })
                        });
                    div()
                        .id("gh-repos")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scrollbar()
                        .child(v_flex().gap_0p5().p_1().children(rows))
                        .into_any_element()
                }
            }
        };
        let main = v_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .gap_2()
            .p_2()
            .children(limited)
            .child(
                Input::new(&self.filter)
                    .cleanable(true)
                    .prefix(Icon::new(IconName::Search).small().text_color(muted_fg)),
            )
            .child(list);
        h_flex()
            .h(height)
            .rounded_md()
            .border_1()
            .border_color(border)
            .overflow_hidden()
            .child(side)
            .child(main)
            .into_any_element()
    }
}

impl Render for GithubPicker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (danger, muted_fg) = (cx.theme().danger, cx.theme().muted_foreground);
        let body = match &self.phase {
            Phase::Checking => crate::skeletons::list(2),
            Phase::Add => self.render_add(cx),
            Phase::Waiting { code, url, .. } => {
                let code = code.lock().ok().and_then(|c| c.clone());
                self.render_waiting(code, url.clone(), cx)
            }
            Phase::Connected { .. } if self.manage => self.render_manage(cx),
            Phase::Connected { .. } => {
                // Shorter in a low window, so the rest of the clone form
                // still fits under it.
                let height =
                    (window.viewport_size().height - px(300.0)).clamp(px(180.0), px(384.0));
                self.render_connected(height, cx)
            }
        };
        v_flex()
            .gap_2()
            .child(body)
            .when_some(self.note.clone(), |d, n| {
                d.child(div().text_xs().text_color(muted_fg).child(n))
            })
            .when_some(self.error.clone(), |d, e| {
                d.child(div().text_sm().text_color(danger).child(e))
            })
    }
}
