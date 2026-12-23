//! The Jira part of the accounts page: connect a Jira Cloud site with an
//! email and an API token, or see who is connected and disconnect.

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, IconName, Sizable as _, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rumbo_config::JiraAccount;
use rumbo_core::account::AccountError;
use rumbo_core::jira;

use crate::state::{settings, t, ta, update_settings};
use crate::theme::base_blue;

pub struct JiraAccountView {
    site: Entity<InputState>,
    email: Entity<InputState>,
    token: Entity<InputState>,
    busy: bool,
    /// The form shows although an account is connected, to add another.
    adding: bool,
    error: Option<String>,
    _subscriptions: Vec<Subscription>,
}

pub fn explain(error: &AccountError, cx: &App) -> String {
    match error {
        AccountError::Unauthorized => t(cx, "jira-error-unauthorized"),
        AccountError::Network(_) => t(cx, "jira-error-network"),
        AccountError::Store(e) => ta(cx, "gh-error-store", [("error", e.clone().into())]),
        AccountError::Other(e) if e == "site not found" => t(cx, "jira-error-site"),
        AccountError::Denied | AccountError::NameTaken | AccountError::Other(_) => {
            t(cx, "jira-error-other")
        }
    }
}

impl JiraAccountView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let site =
            cx.new(|cx| InputState::new(window, cx).placeholder(t(cx, "jira-site-placeholder")));
        let email =
            cx.new(|cx| InputState::new(window, cx).placeholder(t(cx, "jira-email-placeholder")));
        let token = cx.new(|cx| {
            InputState::new(window, cx)
                .masked(true)
                .placeholder(t(cx, "jira-token-placeholder"))
        });
        let enter = |this: &mut Self,
                     _: &Entity<InputState>,
                     e: &InputEvent,
                     w: &mut Window,
                     cx: &mut Context<Self>| {
            if let InputEvent::PressEnter { .. } = e {
                this.connect(w, cx);
            }
        };
        let subscriptions = vec![
            cx.subscribe_in(&site, window, enter),
            cx.subscribe_in(&email, window, enter),
            cx.subscribe_in(&token, window, enter),
        ];
        Self {
            site,
            email,
            token,
            busy: false,
            adding: false,
            error: None,
            _subscriptions: subscriptions,
        }
    }

    fn connect(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let value = |s: &Entity<InputState>, cx: &App| s.read(cx).value().trim().to_string();
        let (site_text, email, token) = (
            value(&self.site, cx),
            value(&self.email, cx),
            value(&self.token, cx),
        );
        let Some(site) = jira::normalize_site(&site_text) else {
            self.error = Some(t(cx, "jira-error-site-format"));
            cx.notify();
            return;
        };
        if email.is_empty() || token.is_empty() {
            self.error = Some(t(cx, "jira-error-missing"));
            cx.notify();
            return;
        }
        self.busy = true;
        self.error = None;
        cx.notify();
        let (s, e) = (site.clone(), email.clone());
        let task = cx
            .background_executor()
            .spawn(async move { jira::connect(&s, &e, &token) });
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            this.update_in(cx, |this, window, cx| {
                this.busy = false;
                match result {
                    Ok(user) => {
                        update_settings(cx, |s| {
                            s.add_jira_account(JiraAccount {
                                site,
                                email,
                                name: user.name,
                            })
                        });
                        this.adding = false;
                        this.site.update(cx, |s, cx| s.set_value("", window, cx));
                        this.token.update(cx, |s, cx| s.set_value("", window, cx));
                    }
                    Err(e) => this.error = Some(explain(&e, cx)),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn disconnect(&mut self, account: &JiraAccount, cx: &mut Context<Self>) {
        match jira::disconnect(&account.site, &account.email) {
            Ok(()) => {
                update_settings(cx, |s| s.remove_jira_account(&account.site, &account.email));
                self.error = None;
            }
            Err(e) => self.error = Some(explain(&e, cx)),
        }
        cx.notify();
    }

    fn render_connected(
        &self,
        i: usize,
        account: JiraAccount,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme();
        let (muted_fg, border, fg) = (theme.muted_foreground, theme.border, theme.foreground);
        let dark = theme.is_dark();
        let host = account.site.trim_start_matches("https://").to_string();
        let site_url = account.site.clone();
        h_flex()
            .px_3()
            .py_2()
            .gap_3()
            .rounded_md()
            .border_1()
            .border_color(border)
            .child(
                Icon::new(IconName::CircleUser)
                    .size_5()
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
                            .text_color(fg)
                            .child(account.name.clone()),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(muted_fg)
                            .truncate()
                            .child(format!("{} · {host}", account.email)),
                    ),
            )
            .child(
                Button::new(("jira-open-site", i))
                    .xsmall()
                    .ghost()
                    .label(t(cx, "jira-open-site"))
                    .on_click(move |_, _, cx| cx.open_url(&site_url)),
            )
            .child(
                Button::new(("jira-disconnect", i))
                    .xsmall()
                    .ghost()
                    .label(t(cx, "gh-disconnect"))
                    .tooltip(t(cx, "jira-disconnect-tip"))
                    .on_click(cx.listener(move |this, _, _, cx| this.disconnect(&account, cx))),
            )
            .into_any_element()
    }

    fn render_form(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let muted_fg = theme.muted_foreground;
        let dark = theme.is_dark();
        let field = |label: String, input: &Entity<InputState>, masked: bool| {
            v_flex()
                .gap_1()
                .child(div().text_xs().text_color(muted_fg).child(label))
                .child(if masked {
                    Input::new(input).mask_toggle()
                } else {
                    Input::new(input)
                })
        };
        v_flex()
            .gap_3()
            .child(
                div()
                    .text_sm()
                    .text_color(muted_fg)
                    .child(t(cx, "jira-connect-why")),
            )
            .child(field(t(cx, "jira-site"), &self.site, false))
            .child(field(t(cx, "jira-email"), &self.email, false))
            .child(field(t(cx, "jira-token"), &self.token, true))
            .child(
                h_flex()
                    .gap_1()
                    .text_xs()
                    .text_color(muted_fg)
                    .child(t(cx, "jira-token-note"))
                    .child(
                        div()
                            .id("jira-token-create")
                            .text_color(base_blue(dark))
                            .cursor_pointer()
                            .child(t(cx, "gh-token-create"))
                            .on_click(|_, _, cx| cx.open_url(jira::TOKEN_URL)),
                    ),
            )
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        Button::new("jira-connect")
                            .small()
                            .primary()
                            .label(t(cx, "jira-connect"))
                            .disabled(self.busy)
                            .on_click(cx.listener(|this, _, w, cx| this.connect(w, cx))),
                    )
                    .when(self.adding && !self.busy, |d| {
                        d.child(
                            Button::new("jira-add-cancel")
                                .small()
                                .ghost()
                                .label(t(cx, "cancel"))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.adding = false;
                                    this.error = None;
                                    cx.notify();
                                })),
                        )
                    })
                    .when(self.busy, |d| {
                        d.child(Spinner::new().xsmall().color(base_blue(dark)))
                    }),
            )
            .into_any_element()
    }
}

impl Render for JiraAccountView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let danger = cx.theme().danger;
        let accounts = settings(cx).jira_accounts.clone();
        let form = accounts.is_empty() || self.adding;
        let rows: Vec<AnyElement> = accounts
            .into_iter()
            .enumerate()
            .map(|(i, a)| self.render_connected(i, a, cx))
            .collect();
        v_flex()
            .gap_2()
            .children(rows)
            .child(if form {
                self.render_form(cx)
            } else {
                h_flex()
                    .child(
                        Button::new("jira-add")
                            .small()
                            .outline()
                            .icon(IconName::Plus)
                            .label(t(cx, "jira-add"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.adding = true;
                                cx.notify();
                            })),
                    )
                    .into_any_element()
            })
            .when_some(self.error.clone(), |d, e| {
                d.child(div().text_sm().text_color(danger).child(e))
            })
    }
}
