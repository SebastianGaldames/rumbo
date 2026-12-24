//! The arrow beside the owner's picture: with which of the connected GitHub
//! accounts the person commits and pushes in this repository. It shows only
//! when two or more of them can write to it, or one was chosen before.

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::{Disableable as _, IconName, Selectable as _, Sizable as _};
use gpui_kit::*;

use rumbo_core::identity::{self, Identity, Person};

use super::RepoView;
use crate::ops::{notify_ok, show_error, spawn_op};
use crate::state::{t, ta};

/// The accounts connected, by id, when they were last looked for. The open
/// repositories ask again when they change.
#[derive(Default, PartialEq)]
pub struct Connected(pub Vec<String>);
impl Global for Connected {}

#[derive(Default)]
pub struct Accounts {
    /// The repository (`owner/name`) asked about.
    asked: Option<String>,
    /// Those who can write to it.
    people: Vec<Person>,
    now: Identity,
}

impl RepoView {
    /// Finds out who can write here, once per repository. With a single
    /// account connected GitHub is not asked.
    pub(super) fn ask_accounts(&mut self, again: bool, cx: &mut Context<Self>) {
        let home = self.home.as_ref();
        let name = home
            .filter(|h| h.host == rumbo_core::account::HOST)
            .map(|h| h.path.clone());
        if self.accounts.asked == name && !again {
            return;
        }
        self.accounts.asked = name.clone();
        let Some(name) = name else {
            self.accounts = Accounts::default();
            return;
        };
        let connection = crate::github_picker::github_connection(cx);
        let (path, repo) = (self.path.clone(), name.clone());
        let task = cx.background_executor().spawn(async move {
            let connection = connection.await;
            let people = match connection.accounts.len() {
                0 | 1 => Vec::new(),
                _ => identity::who_can(&connection, &repo),
            };
            (people, identity::of(&path))
        });
        cx.spawn(async move |this, cx| {
            let (people, now) = task.await;
            this.update(cx, |this, cx| {
                if this.accounts.asked.as_ref() == Some(&name) {
                    this.accounts.people = people;
                    this.accounts.now = now;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn commit_as(&mut self, person: Option<Person>, w: &mut Window, cx: &mut Context<Self>) {
        let path = self.path.clone();
        spawn_op(
            w,
            cx,
            move || identity::choose(&path, person.as_ref()).map(|()| identity::of(&path)),
            |this: &mut Self, result, w, cx| {
                match result {
                    Ok(now) => {
                        let text = match &now.chosen {
                            Some(p) => {
                                let args = [
                                    ("name", p.login.clone().into()),
                                    ("email", p.email.clone().into()),
                                ];
                                ta(cx, "account-chosen", args)
                            }
                            None => t(cx, "account-back"),
                        };
                        this.accounts.now = now;
                        notify_ok(w, text, cx);
                    }
                    Err(e) => show_error(w, t(cx, "account-failed"), &e, cx),
                }
                cx.notify();
            },
        );
    }

    pub(super) fn render_account_menu(
        &self,
        busy: bool,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let Accounts { people, now, .. } = &self.accounts;
        if people.len() < 2 && now.chosen.is_none() {
            return None;
        }
        let mut people = people.clone();
        let chosen = now.chosen.as_ref().map(|p| p.login.clone());
        // The one chosen, even if it is not connected any more.
        if let Some(p) = &now.chosen
            && !people.iter().any(|o| o.login == p.login)
        {
            people.push(p.clone());
        }
        let tip = match &now.chosen {
            Some(p) => ta(
                cx,
                "account-now",
                [
                    ("name", p.login.clone().into()),
                    ("email", p.email.clone().into()),
                ],
            ),
            None => t(cx, "choose-account"),
        };
        let git = match now.git_email.as_str() {
            "" => t(cx, "account-git"),
            email => format!("{} · {email}", t(cx, "account-git")),
        };
        let mut items = vec![(git, None)];
        items.extend(
            people
                .into_iter()
                .map(|p| (format!("{} · {}", p.login, p.email), Some(p))),
        );
        let weak = cx.entity().downgrade();
        let menu = Button::new("choose-account")
            .xsmall()
            .ghost()
            .icon(IconName::ChevronDown)
            .accessibility_label(tip.clone())
            .tooltip(tip)
            // Not to forget that commits go as someone else.
            .selected(chosen.is_some())
            .disabled(busy)
            .dropdown_menu(move |mut menu, _, _| {
                for (label, person) in &items {
                    let current = person.as_ref().map(|p| &p.login) == chosen.as_ref();
                    let (weak, person) = (weak.clone(), person.clone());
                    menu = menu.item(PopupMenuItem::new(label.clone()).checked(current).on_click(
                        move |_, w, cx| {
                            if !current {
                                let person = person.clone();
                                weak.update(cx, |this, cx| this.commit_as(person, w, cx))
                                    .ok();
                            }
                        },
                    ));
                }
                menu
            });
        Some(menu.into_any_element())
    }
}
