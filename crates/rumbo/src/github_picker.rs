//! "From GitHub" in the clone form: connecting (through `gh`, the browser
//! or a token) and picking one of the person's repositories or of their
//! organizations.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, IconName, Sizable as _, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use rumbo_core::account::{self, Account, AccountError, Owner, RepoInfo, Via};

use crate::state::{i18n, t, ta};
use crate::theme::base_blue;

/// A repository was chosen: its clone address and its name.
pub struct Picked {
    pub url: String,
    pub name: String,
}

impl EventEmitter<Picked> for GithubPicker {}

enum Phase {
    Checking,
    Disconnected {
        gh_installed: bool,
    },
    /// Waiting for the person to allow access in the browser.
    Waiting {
        code: Arc<Mutex<Option<String>>>,
        url: String,
        cancel: Arc<AtomicBool>,
    },
    Connected {
        account: Account,
        orgs: Vec<String>,
        owner: Owner,
        /// `None` while loading.
        repos: Option<Result<Vec<RepoInfo>, String>>,
    },
}

pub struct GithubPicker {
    phase: Phase,
    token: Entity<InputState>,
    filter: Entity<InputState>,
    selected: Option<String>,
    error: Option<String>,
    busy: bool,
    _subscriptions: Vec<Subscription>,
}

fn explain(error: &AccountError, cx: &App) -> String {
    match error {
        AccountError::Unauthorized => t(cx, "gh-error-unauthorized"),
        AccountError::Network(_) => t(cx, "gh-error-network"),
        AccountError::Denied => t(cx, "gh-error-denied"),
        AccountError::Store(e) => ta(cx, "gh-error-store", [("error", e.clone().into())]),
        AccountError::Other(e) => e.lines().last().unwrap_or_default().to_string(),
    }
}

impl GithubPicker {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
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
            token,
            filter,
            selected: None,
            error: None,
            busy: false,
            _subscriptions: subscriptions,
        };
        this.check(cx);
        this
    }

    /// Looks for a `gh` login or a stored token.
    fn check(&mut self, cx: &mut Context<Self>) {
        self.phase = Phase::Checking;
        let task = cx
            .background_executor()
            .spawn(async move { account::connection() });
        cx.spawn(async move |this, cx| {
            let c = task.await;
            this.update(cx, |this, cx| match c.account {
                Some(a) => this.connected(a, cx),
                None => {
                    this.phase = Phase::Disconnected {
                        gh_installed: c.gh_installed,
                    };
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn connected(&mut self, account: Account, cx: &mut Context<Self>) {
        self.error = None;
        self.phase = Phase::Connected {
            account: account.clone(),
            orgs: Vec::new(),
            owner: Owner::Me,
            repos: None,
        };
        let a = account.clone();
        let task = cx
            .background_executor()
            .spawn(async move { account::orgs(&a) });
        cx.spawn(async move |this, cx| {
            let orgs = task.await.unwrap_or_default();
            this.update(cx, |this, cx| {
                if let Phase::Connected { orgs: o, .. } = &mut this.phase {
                    *o = orgs;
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
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                let unauthorized = matches!(result, Err(AccountError::Unauthorized));
                let text = result.map_err(|e| explain(&e, cx));
                if let Phase::Connected { repos, .. } = &mut this.phase {
                    *repos = Some(text);
                }
                // A revoked token: forget it and offer to connect again.
                if unauthorized
                    && let Phase::Connected { account, .. } = &this.phase
                    && matches!(account.via, Via::Token(_))
                {
                    let _ = account::forget_token();
                    this.error = Some(t(cx, "gh-error-unauthorized"));
                    this.check(cx);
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
        self.phase = Phase::Waiting { code, url, cancel };
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(250))
                    .await;
                let going = this
                    .update(cx, |this, cx| {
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

    fn login_with_gh(&mut self, cx: &mut Context<Self>) {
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
                Ok(()) => this.check(cx),
                Err(e) if e == "cancelled" => this.check(cx),
                Err(e) => {
                    this.error = Some(e.lines().last().unwrap_or_default().to_string());
                    this.check(cx);
                }
            })
            .ok();
        })
        .detach();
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
                cx.open_url(&device.verification_uri);
                this.wait_in_browser(device.verification_uri.clone(), code, cancel.clone(), cx);
                let task = cx
                    .background_executor()
                    .spawn(async move { account::device_wait(&device, &cancel) });
                cx.spawn(async move |this, cx| {
                    let result = task.await;
                    this.update(cx, |this, cx| match result {
                        Ok(a) => this.connected(a, cx),
                        Err(e) => {
                            this.error = Some(explain(&e, cx));
                            this.check(cx);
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
                        this.connected(a, cx);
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

    fn disconnect(&mut self, cx: &mut Context<Self>) {
        if let Err(e) = account::forget_token() {
            self.error = Some(explain(&e, cx));
        }
        self.check(cx);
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

    fn render_disconnected(&self, gh_installed: bool, cx: &mut Context<Self>) -> AnyElement {
        let muted_fg = cx.theme().muted_foreground;
        let browser = account::CLIENT_ID.is_some();
        v_flex()
            .gap_3()
            .child(
                div()
                    .text_sm()
                    .text_color(muted_fg)
                    .child(t(cx, "gh-connect-why")),
            )
            .when(gh_installed || browser, |d| {
                d.child(
                    h_flex()
                        .gap_2()
                        .when(gh_installed, |d| {
                            d.child(
                                Button::new("gh-connect-gh")
                                    .small()
                                    .primary()
                                    .label(t(cx, "gh-connect"))
                                    .tooltip(t(cx, "gh-connect-gh-tip"))
                                    .on_click(cx.listener(|this, _, _, cx| this.login_with_gh(cx))),
                            )
                        })
                        .when(!gh_installed && browser, |d| {
                            d.child(
                                Button::new("gh-connect-browser")
                                    .small()
                                    .primary()
                                    .label(t(cx, "gh-connect"))
                                    .tooltip(t(cx, "gh-connect-browser-tip"))
                                    .disabled(self.busy)
                                    .on_click(
                                        cx.listener(|this, _, _, cx| this.login_in_browser(cx)),
                                    ),
                            )
                        }),
                )
            })
            .when(!gh_installed, |d| {
                d.child(
                    div()
                        .text_xs()
                        .text_color(muted_fg)
                        .child(t(cx, "gh-no-gh")),
                )
            })
            .child(
                v_flex()
                    .gap_1()
                    .child(
                        div()
                            .text_xs()
                            .text_color(muted_fg)
                            .child(t(cx, "gh-token-label")),
                    )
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
                        h_flex()
                            .gap_1()
                            .text_xs()
                            .text_color(muted_fg)
                            .child(t(cx, "gh-token-note"))
                            .child(
                                div()
                                    .id("gh-token-create")
                                    .text_color(base_blue(cx.theme().is_dark()))
                                    .cursor_pointer()
                                    .child(t(cx, "gh-token-create"))
                                    .on_click(|_, _, cx| cx.open_url(account::TOKEN_URL)),
                            ),
                    ),
            )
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
        v_flex()
            .gap_3()
            .items_center()
            .py_2()
            .child(
                div()
                    .text_sm()
                    .text_center()
                    .child(t(cx, "gh-waiting-steps")),
            )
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
                    .child(code.clone().unwrap_or_else(|| "····-····".into())),
            )
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        Button::new("gh-open")
                            .small()
                            .primary()
                            .label(t(cx, "gh-open-github"))
                            .disabled(code.is_none())
                            .on_click(move |_, _, cx| {
                                if let Some(code) = &code {
                                    cx.write_to_clipboard(ClipboardItem::new_string(code.clone()));
                                }
                                cx.open_url(&url);
                            }),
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

    fn render_connected(&self, cx: &mut Context<Self>) -> AnyElement {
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
        let (muted_fg, border, hover, fg) = (
            theme.muted_foreground,
            theme.border,
            theme.list_hover,
            theme.foreground,
        );
        let dark = theme.is_dark();
        let selected_bg = base_blue(dark).opacity(0.15);
        let weak = cx.entity().downgrade();
        let me = account.login.clone();
        let owner_label = match owner {
            Owner::Me => ta(cx, "gh-owner-me", [("login", me.clone().into())]),
            Owner::Org(o) => o.clone(),
        };
        let (owners_me, owners_orgs, current) = (me.clone(), orgs.clone(), owner.clone());
        let owner_menu = Button::new("gh-owner")
            .small()
            .outline()
            .label(owner_label)
            .dropdown_caret(true)
            .dropdown_menu(move |mut menu, _, cx| {
                let label = ta(cx, "gh-owner-me", [("login", owners_me.clone().into())]);
                let weak_me = weak.clone();
                menu = menu.item(
                    PopupMenuItem::new(label)
                        .checked(current == Owner::Me)
                        .on_click(move |_, _, cx| {
                            weak_me.update(cx, |this, cx| this.load(Owner::Me, cx)).ok();
                        }),
                );
                if !owners_orgs.is_empty() {
                    menu = menu.separator();
                }
                for org in &owners_orgs {
                    let (org, weak) = (org.clone(), weak.clone());
                    let checked = current == Owner::Org(org.clone());
                    menu = menu.item(PopupMenuItem::new(org.clone()).checked(checked).on_click(
                        move |_, _, cx| {
                            weak.update(cx, |this, cx| this.load(Owner::Org(org.clone()), cx))
                                .ok();
                        },
                    ));
                }
                menu
            });
        let via = match account.via {
            Via::Gh => t(cx, "gh-via-gh"),
            Via::Token(_) => t(cx, "gh-via-token"),
        };
        let header = h_flex()
            .gap_2()
            .text_xs()
            .text_color(muted_fg)
            .child(Icon::new(IconName::CircleUser).xsmall())
            .child(div().flex_1().truncate().child(ta(
                cx,
                "gh-connected-as",
                [("login", me.into()), ("via", via.into())],
            )))
            .when(matches!(account.via, Via::Token(_)), |d| {
                d.child(
                    Button::new("gh-disconnect")
                        .xsmall()
                        .ghost()
                        .label(t(cx, "gh-disconnect"))
                        .on_click(cx.listener(|this, _, _, cx| this.disconnect(cx))),
                )
            })
            .when(account.via == Via::Gh && !account.limited, |d| {
                d.child(
                    Button::new("gh-relogin")
                        .xsmall()
                        .ghost()
                        .label(t(cx, "gh-login-again"))
                        .tooltip(t(cx, "gh-login-again-tip"))
                        .on_click(cx.listener(|this, _, _, cx| this.login_with_gh(cx))),
                )
            });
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
            None => h_flex()
                .h(px(120.0))
                .justify_center()
                .child(Spinner::new().small().color(base_blue(dark)))
                .into_any_element(),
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
                    let rows = shown.into_iter().enumerate().map(|(i, r)| {
                        let selected = self.selected.as_deref() == Some(r.full_name.as_str());
                        let picked = (r.full_name.clone(), r.clone_url.clone(), r.name.clone());
                        v_flex()
                            .id(("gh-repo", i))
                            .px_2()
                            .py_1p5()
                            .gap_0p5()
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
                                h_flex()
                                    .gap_1p5()
                                    .text_sm()
                                    .text_color(fg)
                                    .child(div().truncate().child(r.full_name.clone()))
                                    .when(r.private, |d| {
                                        d.child(
                                            Icon::new(crate::icons::PRIVATE)
                                                .xsmall()
                                                .text_color(muted_fg),
                                        )
                                    })
                                    .when(r.archived, |d| {
                                        d.child(
                                            div()
                                                .text_xs()
                                                .text_color(muted_fg)
                                                .child(t(cx, "gh-archived")),
                                        )
                                    })
                                    .child(div().flex_1())
                                    .when_some(r.pushed, |d, p| {
                                        d.child(
                                            div()
                                                .flex_none()
                                                .text_xs()
                                                .text_color(muted_fg)
                                                .child(i18n.ago(p)),
                                        )
                                    }),
                            )
                            .when(!r.description.is_empty(), |d| {
                                d.child(
                                    div()
                                        .text_xs()
                                        .text_color(muted_fg)
                                        .truncate()
                                        .child(r.description.clone()),
                                )
                            })
                    });
                    div()
                        .id("gh-repos")
                        .overflow_y_scrollbar()
                        .max_h(px(260.0))
                        .child(v_flex().gap_0p5().children(rows))
                        .into_any_element()
                }
            }
        };
        v_flex()
            .gap_2()
            .child(header)
            .children(limited)
            .child(
                h_flex().gap_2().child(owner_menu).child(
                    div()
                        .flex_1()
                        .child(Input::new(&self.filter).small().cleanable(true)),
                ),
            )
            .child(
                div()
                    .rounded_md()
                    .border_1()
                    .border_color(border)
                    .p_1()
                    .child(list),
            )
            .into_any_element()
    }
}

impl Render for GithubPicker {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let danger = cx.theme().danger;
        let body = match &self.phase {
            Phase::Checking => h_flex()
                .h(px(80.0))
                .justify_center()
                .child(Spinner::new().small())
                .into_any_element(),
            Phase::Disconnected { gh_installed } => self.render_disconnected(*gh_installed, cx),
            Phase::Waiting { code, url, .. } => {
                let code = code.lock().ok().and_then(|c| c.clone());
                self.render_waiting(code, url.clone(), cx)
            }
            Phase::Connected { .. } => self.render_connected(cx),
        };
        v_flex()
            .gap_2()
            .child(body)
            .when_some(self.error.clone(), |d, e| {
                d.child(div().text_sm().text_color(danger).child(e))
            })
    }
}
