//! Which Jira a folder uses: a connected account and one or more of its
//! projects. Everything about tasks (the section, the board, branches and
//! cards) follows it; a folder without one shows no cards. The same Jira
//! can serve several folders.

use std::path::{Path, PathBuf};

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::{ActiveTheme as _, Sizable as _, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use rumbo_config::{JiraAccount, JiraLink, Settings};
use rumbo_core::jira::{Login, Project};

use crate::jira_account::explain;
use crate::state::{settings, t, ta, update_settings};

/// The folder whose Jira a repository uses (its project's, or its own when
/// it was opened without one), and its name.
pub fn place_of(repo: &Path, cx: &App) -> (PathBuf, String) {
    place_in(settings(cx), repo)
}

pub fn place_in(s: &Settings, repo: &Path) -> (PathBuf, String) {
    let project = s.project_of(repo).and_then(|i| s.projects.get(i));
    if let Some(p) = project
        && let Some(root) = &p.root
    {
        return (root.clone(), p.name.clone());
    }
    (repo.to_path_buf(), folder_name(repo))
}

pub fn folder_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

/// The Jira a folder uses, for requests.
pub fn login_for(place: &Path, cx: &App) -> Option<Login> {
    login_in(settings(cx), place)
}

pub fn login_in(s: &Settings, place: &Path) -> Option<Login> {
    s.jira_link(place).map(|l| Login {
        site: l.site.clone(),
        email: l.email.clone(),
        projects: l.projects.clone(),
    })
}

/// `acme.atlassian.net · WEB, API`, to show what a folder uses.
pub fn describe(link: &JiraLink) -> String {
    format!(
        "{} · {}",
        link.site.trim_start_matches("https://"),
        link.projects.join(", ")
    )
}

pub struct LinkForm {
    place: PathBuf,
    accounts: Vec<JiraAccount>,
    account: usize,
    /// `None` while they are read.
    projects: Option<Vec<Project>>,
    chosen: Vec<String>,
    linked: bool,
    error: Option<String>,
    generation: u64,
    scroll: ScrollHandle,
}

/// Asks which Jira the folder uses. There must be an account connected.
pub fn open(place: PathBuf, name: String, window: &mut Window, cx: &mut App) {
    let accounts = settings(cx).jira_accounts.clone();
    if accounts.is_empty() {
        return;
    }
    let link = settings(cx).jira_link(&place).cloned();
    let form = cx.new(|cx| {
        let account = link
            .as_ref()
            .and_then(|l| {
                accounts
                    .iter()
                    .position(|a| a.site == l.site && a.email == l.email)
            })
            .unwrap_or(0);
        let mut form = LinkForm {
            place,
            accounts,
            account,
            projects: None,
            chosen: Vec::new(),
            linked: link.is_some(),
            error: None,
            generation: 0,
            scroll: ScrollHandle::new(),
        };
        form.choose_account(account, cx);
        form.chosen = link.map(|l| l.projects).unwrap_or_default();
        form
    });
    let title = ta(cx, "jira-link-title", [("name", name.into())]);
    let (ok, cancel) = (t(cx, "jira-link-save"), t(cx, "cancel"));
    crate::glass::open_alert(window, cx, move |alert, _, _| {
        let form_ok = form.clone();
        alert
            .width(px(480.0))
            .title(SharedString::from(title.clone()))
            .child(form.clone())
            .confirm()
            .ok_text(ok.clone())
            .cancel_text(cancel.clone())
            .on_ok(move |_, _, cx| form_ok.update(cx, |f, cx| f.save(cx)))
    });
}

impl LinkForm {
    fn choose_account(&mut self, i: usize, cx: &mut Context<Self>) {
        self.account = i;
        self.projects = None;
        self.chosen.clear();
        self.error = None;
        self.generation += 1;
        let generation = self.generation;
        let account = &self.accounts[i];
        let login = Login {
            site: account.site.clone(),
            email: account.email.clone(),
            projects: Vec::new(),
        };
        let task = cx
            .background_executor()
            .spawn(async move { login.all_projects() });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                if this.generation != generation {
                    return;
                }
                match result {
                    Ok(projects) => {
                        if projects.is_empty() {
                            this.error = Some(t(cx, "jira-link-none"));
                        } else if let [only] = &projects[..] {
                            this.chosen = vec![only.key.clone()];
                        }
                        this.projects = Some(projects);
                    }
                    Err(e) => {
                        this.error = Some(explain(&e, cx));
                        this.projects = Some(Vec::new());
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Saves the choice. Returns whether the dialog can close.
    fn save(&mut self, cx: &mut Context<Self>) -> bool {
        if self.chosen.is_empty() {
            if self.error.is_none() && self.projects.is_some() {
                self.error = Some(t(cx, "jira-link-empty"));
                cx.notify();
            }
            return false;
        }
        let account = &self.accounts[self.account];
        let link = JiraLink {
            place: self.place.clone(),
            site: account.site.clone(),
            email: account.email.clone(),
            projects: self.chosen.clone(),
            board: None,
        };
        update_settings(cx, |s| s.set_jira_link(link));
        cx.refresh_windows();
        true
    }
}

impl Render for LinkForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let (muted_fg, danger) = (theme.muted_foreground, theme.danger);
        let label =
            |a: &JiraAccount| format!("{} · {}", a.site.trim_start_matches("https://"), a.email);
        let accounts: Vec<String> = self.accounts.iter().map(label).collect();
        let current = self.account;
        let weak = cx.entity().downgrade();
        let account = Button::new("jira-link-account")
            .outline()
            .small()
            .label(accounts[current].clone())
            .dropdown_caret(true)
            .dropdown_menu(move |mut menu, _, _| {
                for (i, name) in accounts.iter().enumerate() {
                    let weak = weak.clone();
                    menu = menu.item(
                        PopupMenuItem::new(name.clone())
                            .checked(i == current)
                            .on_click(move |_, _, cx| {
                                weak.update(cx, |this, cx| this.choose_account(i, cx)).ok();
                            }),
                    );
                }
                menu
            });
        let projects: Vec<AnyElement> = match &self.projects {
            None => vec![crate::skeletons::lines(3)],
            Some(projects) => projects
                .iter()
                .enumerate()
                .map(|(i, p)| {
                    let key = p.key.clone();
                    Checkbox::new(("jira-link-project", i))
                        .small()
                        .checked(self.chosen.contains(&p.key))
                        .label(format!("{} ({})", p.name, p.key))
                        .on_click(cx.listener(move |this, on: &bool, _, cx| {
                            this.chosen.retain(|k| *k != key);
                            if *on {
                                this.chosen.push(key.clone());
                            }
                            this.error = None;
                            cx.notify();
                        }))
                        .into_any_element()
                })
                .collect(),
        };
        v_flex()
            .gap_3()
            .pt_1()
            .child(
                div()
                    .text_sm()
                    .text_color(muted_fg)
                    .child(t(cx, "jira-link-about")),
            )
            .child(h_flex().child(account))
            .child(
                v_flex()
                    .id("jira-link-projects")
                    .max_h(px(260.0))
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .gap_2()
                    .children(projects),
            )
            .when_some(self.error.clone(), |d, e| {
                d.child(div().text_xs().text_color(danger).child(e))
            })
            .when(self.linked, |d| {
                d.child(
                    h_flex().child(
                        Button::new("jira-link-remove")
                            .link()
                            .xsmall()
                            .label(t(cx, "jira-link-remove"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                let place = this.place.clone();
                                update_settings(cx, |s| s.remove_jira_link(&place));
                                window.close_dialog(cx);
                                cx.refresh_windows();
                            })),
                    ),
                )
            })
    }
}

/// The folder and name of each project, the last one opened first.
pub fn project_folders(s: &Settings) -> Vec<(PathBuf, String)> {
    s.projects_by_recency()
        .into_iter()
        .filter_map(|i| {
            let p = &s.projects[i];
            Some((p.root.clone()?, p.name.clone()))
        })
        .collect()
}

/// Every folder and the Jira it uses, with a button to choose it.
pub fn list(cx: &App) -> AnyElement {
    let theme = cx.theme();
    let (muted_fg, border, card) = (theme.muted_foreground, theme.border, theme.sidebar);
    let s = settings(cx);
    let mut places = project_folders(s);
    // Repositories opened without a folder that have one of their own.
    for link in &s.jira_links {
        if !places.iter().any(|(p, _)| *p == link.place) {
            places.push((link.place.clone(), folder_name(&link.place)));
        }
    }
    let rows = places.into_iter().enumerate().map(|(i, (place, name))| {
        let link = s.jira_link(&place);
        let (what, action) = match link {
            Some(l) => (describe(l), "jira-link-change"),
            None => (t(cx, "jira-link-off"), "jira-link-choose"),
        };
        let label = name.clone();
        h_flex()
            .px_4()
            .py_2p5()
            .gap_3()
            .when(i > 0, |d| d.border_t_1().border_color(border))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(div().text_sm().truncate().child(label))
                    .child(div().text_xs().text_color(muted_fg).truncate().child(what)),
            )
            .child(
                Button::new(("jira-link", i))
                    .outline()
                    .small()
                    .label(t(cx, action))
                    .on_click(move |_, window, cx| open(place.clone(), name.clone(), window, cx)),
            )
    });
    v_flex()
        .gap_2()
        .child(
            div()
                .text_base()
                .font_weight(FontWeight::SEMIBOLD)
                .child(t(cx, "jira-links")),
        )
        .child(
            div()
                .text_sm()
                .text_color(muted_fg)
                .child(t(cx, "jira-links-about")),
        )
        .child(
            v_flex()
                .rounded_lg()
                .border_1()
                .border_color(border)
                .bg(crate::glass::reading(card, cx))
                .overflow_hidden()
                .children(rows),
        )
        .into_any_element()
}
