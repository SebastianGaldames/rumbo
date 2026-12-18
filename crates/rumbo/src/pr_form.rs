//! The form to create a pull request from the current branch: title,
//! description, base branch and draft.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::component::button::Button;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::{
    ActiveTheme as _, Icon, IconName, Sizable as _, WindowExt as _, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use rumbo_core::forge::NewPr;

use crate::state::{t, ta};

type Submit = Rc<dyn Fn(NewPr, &mut Window, &mut App)>;

/// How to fill the form.
pub struct PrFormSpec {
    /// "Create pull request" or "Create merge request".
    pub title: String,
    pub head: String,
    pub base: String,
    /// Branches the pull request can go into.
    pub bases: Vec<String>,
    pub pr_title: String,
    pub body: String,
}

pub struct PrForm {
    head: String,
    base: String,
    bases: Rc<Vec<String>>,
    title: Entity<InputState>,
    body: Entity<TextareaState>,
    draft: bool,
    error: Option<String>,
    submitted: bool,
    on_submit: Submit,
    _subscriptions: Vec<Subscription>,
}

impl PrForm {
    pub fn open(
        spec: PrFormSpec,
        window: &mut Window,
        cx: &mut App,
        on_submit: impl Fn(NewPr, &mut Window, &mut App) + 'static,
    ) {
        let PrFormSpec {
            title: dialog_title,
            head,
            base,
            bases,
            pr_title,
            body,
        } = spec;
        let title_placeholder = t(cx, "pr-form-title-placeholder");
        let body_placeholder = t(cx, "pr-form-body-placeholder");
        let form = cx.new(|cx| {
            let title = cx.new(|cx| {
                let mut s = InputState::new(window, cx).placeholder(title_placeholder);
                s.set_value(pr_title, window, cx);
                s
            });
            let body_state = cx.new(|cx| {
                let mut s = TextareaState::new(window, cx)
                    .auto_grow(5, 12)
                    .placeholder(body_placeholder);
                s.set_value(body, window, cx);
                s
            });
            let subscriptions = vec![cx.subscribe_in(
                &title,
                window,
                |this: &mut PrForm, _, event: &InputEvent, _, cx| {
                    if matches!(event, InputEvent::Change) && this.error.take().is_some() {
                        cx.notify();
                    }
                },
            )];
            PrForm {
                head,
                base,
                bases: Rc::new(bases),
                title,
                body: body_state,
                draft: false,
                error: None,
                submitted: false,
                on_submit: Rc::new(on_submit),
                _subscriptions: subscriptions,
            }
        });
        let ok_label = t(cx, "pr-form-create");
        let cancel = t(cx, "cancel");
        let first = Cell::new(true);
        window.open_alert_dialog(cx, move |alert, window, cx| {
            if first.replace(false) {
                let input = form.read(cx).title.clone();
                input.update(cx, |s, cx| s.focus(window, cx));
            }
            let form_ok = form.clone();
            alert
                .width(px(560.0))
                .title(SharedString::from(dialog_title.clone()))
                .child(form.clone())
                .confirm()
                .ok_text(ok_label.clone())
                .cancel_text(cancel.clone())
                .on_ok(move |_, window, cx| form_ok.update(cx, |f, cx| f.submit(window, cx)))
        });
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.submitted {
            return true;
        }
        let title = self.title.read(cx).value().trim().to_string();
        if title.is_empty() {
            self.error = Some(t(cx, "pr-form-title-empty"));
            cx.notify();
            return false;
        }
        if self.base == self.head {
            self.error = Some(t(cx, "pr-form-same-branch"));
            cx.notify();
            return false;
        }
        self.submitted = true;
        let new = NewPr {
            title,
            body: self.body.read(cx).value().trim().to_string(),
            head: self.head.clone(),
            base: self.base.clone(),
            draft: self.draft,
        };
        (self.on_submit.clone())(new, window, cx);
        true
    }

    fn base_picker(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let bases = self.bases.clone();
        let chosen = self.base.clone();
        let weak = cx.entity().downgrade();
        Button::new("pr-base")
            .outline()
            .small()
            .label(self.base.clone())
            .dropdown_caret(true)
            .dropdown_menu(move |mut menu, _, _| {
                for name in bases.iter() {
                    let (weak, name) = (weak.clone(), name.clone());
                    menu = menu.item(
                        PopupMenuItem::new(name.clone())
                            .checked(name == chosen)
                            .on_click(move |_, _, cx| {
                                let name = name.clone();
                                weak.update(cx, |this, cx| {
                                    this.base = name;
                                    this.error = None;
                                    cx.notify();
                                })
                                .ok();
                            }),
                    );
                }
                menu.max_h(px(320.0)).scrollable(true)
            })
    }
}

impl Render for PrForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let (muted_fg, danger, muted, fg) = (
            theme.muted_foreground,
            theme.danger,
            theme.muted,
            theme.foreground,
        );
        let mono = theme.mono_font_family.clone();
        let label = |text: String| div().text_xs().text_color(muted_fg).child(text);
        v_flex()
            .gap_3()
            .pt_1()
            .child(
                h_flex()
                    .gap_2()
                    .text_sm()
                    .child(label(t(cx, "pr-form-from")))
                    .child(
                        div()
                            .px_1p5()
                            .rounded_sm()
                            .bg(muted)
                            .font_family(mono)
                            .text_xs()
                            .text_color(fg)
                            .child(self.head.clone()),
                    )
                    .child(
                        Icon::new(IconName::ArrowRight)
                            .xsmall()
                            .text_color(muted_fg),
                    )
                    .child(self.base_picker(cx)),
            )
            .child(
                v_flex()
                    .gap_1()
                    .child(label(t(cx, "pr-form-title")))
                    .child(Input::new(&self.title)),
            )
            .child(
                v_flex()
                    .gap_1()
                    .child(label(t(cx, "pr-form-body")))
                    .child(Textarea::new(&self.body)),
            )
            .child(
                Checkbox::new("pr-draft")
                    .small()
                    .checked(self.draft)
                    .label(t(cx, "pr-form-draft"))
                    .on_click(cx.listener(|this, checked: &bool, _, cx| {
                        this.draft = *checked;
                        cx.notify();
                    })),
            )
            .child(label(ta(
                cx,
                "pr-form-note",
                [("base", self.base.clone().into())],
            )))
            .when_some(self.error.clone(), |d, e| {
                d.child(div().text_xs().text_color(danger).child(e))
            })
    }
}
