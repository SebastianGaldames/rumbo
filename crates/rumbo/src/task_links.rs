//! Choosing a card to link: how the two relate, and a search among the
//! cards of the chosen projects. Used by a card's dialog and by the form
//! that makes one; what to do with the choice is theirs ([`Picked`]).

use std::time::Duration;

use gpui_kit::component::button::Button;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::{ActiveTheme as _, Disableable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::*;

use rumbo_core::jira::Login;
use rumbo_core::jira::card::{LinkKind, Related};

use crate::state::t;
use crate::task_view::{dot, problem};

/// The person chose a card.
pub struct Picked {
    pub kind: LinkKind,
    pub card: Related,
}

pub struct LinkPicker {
    login: Login,
    search: Entity<InputState>,
    kinds: Vec<LinkKind>,
    kind: usize,
    /// Cards found; `None` while they are searched.
    found: Option<Vec<Related>>,
    /// Cards not to offer, by key.
    without: Vec<String>,
    generation: u64,
    error: Option<String>,
    _subscription: Subscription,
}

impl EventEmitter<Picked> for LinkPicker {}

impl LinkPicker {
    pub fn new(login: Login, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search =
            cx.new(|cx| InputState::new(window, cx).placeholder(t(cx, "task-link-placeholder")));
        let subscription = cx.subscribe(&search, |this, _, e: &InputEvent, cx| {
            if matches!(e, InputEvent::Change) {
                this.find(cx);
            }
        });
        Self {
            login,
            search,
            kinds: Vec::new(),
            kind: 0,
            found: None,
            without: Vec::new(),
            generation: 0,
            error: None,
            _subscription: subscription,
        }
    }

    /// Starts a new search, leaving out the cards `without`.
    pub fn start(&mut self, without: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.without = without;
        self.search.update(cx, |s, cx| {
            s.set_value("", window, cx);
            s.focus(window, cx);
        });
        self.find(cx);
        if self.kinds.is_empty() {
            self.load_kinds(cx);
        }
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

    /// Searches once typing stops for a moment.
    fn find(&mut self, cx: &mut Context<Self>) {
        self.generation += 1;
        let generation = self.generation;
        let words = self.search.read(cx).value().to_string();
        self.found = None;
        self.error = None;
        cx.notify();
        let login = self.login.clone();
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(300))
                .await;
            let current = this.read_with(cx, |this, _| this.generation == generation);
            if !current.unwrap_or(false) {
                return;
            }
            let result = cx
                .background_executor()
                .spawn(async move { login.find_cards(&words) })
                .await;
            this.update(cx, |this, cx| {
                if this.generation != generation {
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

    fn pick(&mut self, card: Related, cx: &mut Context<Self>) {
        if let Some(kind) = self.kinds.get(self.kind).cloned() {
            cx.emit(Picked { kind, card });
        }
    }
}

impl Render for LinkPicker {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let (muted_fg, hover, border) = (theme.muted_foreground, theme.list_hover, theme.border);
        let danger = theme.danger;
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
            .disabled(labels.is_empty())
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
            Some(cards) => cards
                .iter()
                .filter(|c| !self.without.contains(&c.key))
                .map(|c| {
                    let card = c.clone();
                    h_flex()
                        .id(SharedString::from(format!("found-{}", c.key)))
                        .px_2()
                        .py_1()
                        .gap_2()
                        .rounded_md()
                        .cursor_pointer()
                        .hover(move |s| s.bg(hover))
                        .on_click(cx.listener(move |this, _, _, cx| this.pick(card.clone(), cx)))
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
                .collect(),
        };
        let none = (found.is_empty() && self.error.is_none()).then(|| {
            div()
                .text_sm()
                .text_color(muted_fg)
                .child(t(cx, "task-link-none"))
        });
        v_flex()
            .mt_1()
            .p_2()
            .gap_2()
            .rounded_md()
            .border_1()
            .border_color(border)
            .child(
                h_flex()
                    .gap_2()
                    .child(kind)
                    .child(div().flex_1().child(Input::new(&self.search).small())),
            )
            .child(v_flex().children(found))
            .children(none)
            .children(
                self.error
                    .clone()
                    .map(|e| div().text_sm().text_color(danger).child(e)),
            )
    }
}
