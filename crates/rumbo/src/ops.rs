//! Running git operations from the views: in the background, with errors
//! explained in plain words, confirmations before anything is lost, and
//! small forms for names.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::component::button::{Button, ButtonVariant, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::{ActiveTheme as _, Sizable as _, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use rumbo_core::Error;
use rumbo_core::problem::{self, Problem};
use rumbo_core::tasks::{split_prefix, with_prefix};

use crate::smooth::SmoothScroll as _;
use crate::state::t;

/// Runs `work` on a background thread, then `done` on the view with its
/// result. The interface never waits for git.
pub fn spawn_op<V: 'static, T: Send + 'static>(
    window: &mut Window,
    cx: &mut Context<V>,
    work: impl FnOnce() -> Result<T, Error> + Send + 'static,
    done: impl FnOnce(&mut V, Result<T, Error>, &mut Window, &mut Context<V>) + 'static,
) {
    cx.spawn_in(window, async move |this, cx| {
        let result = cx.background_executor().spawn(async move { work() }).await;
        this.update_in(cx, |this, window, cx| done(this, result, window, cx))
            .ok();
    })
    .detach();
}

/// A short message in the corner that goes away on its own.
pub fn notify_ok(window: &mut Window, message: String, cx: &mut App) {
    window.push_notification(Notification::success(message), cx);
}

pub fn notify_info(window: &mut Window, message: String, cx: &mut App) {
    window.push_notification(Notification::info(message), cx);
}

/// Removes terminal color codes that hooks often print.
fn strip_ansi(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            if chars.peek() == Some(&'[') {
                chars.next();
                for c in chars.by_ref() {
                    if c.is_ascii_alphabetic() {
                        break;
                    }
                }
            }
            continue;
        }
        out.push(c);
    }
    out
}

/// Message id explaining a problem.
fn problem_text(problem: &Problem) -> &'static str {
    match problem {
        Problem::LocalChanges(_) => "problem-local-changes",
        Problem::UntrackedFiles(_) => "problem-untracked",
        Problem::NotMerged => "problem-not-merged",
        Problem::AlreadyExists => "problem-exists",
        Problem::InvalidName => "problem-invalid-name",
        Problem::BranchInUse => "problem-branch-in-use",
        Problem::NothingToCommit => "problem-nothing-to-commit",
        Problem::IdentityUnknown => "problem-identity",
        Problem::PatchDoesNotApply => "problem-patch",
        Problem::Locked => "problem-locked",
        Problem::Unmerged => "problem-unmerged",
        Problem::SigningFailed => "problem-signing",
        Problem::Hook => "problem-hook",
        Problem::AuthFailed => "problem-auth",
        Problem::SshFailed => "problem-ssh",
        Problem::Network => "problem-network",
        Problem::RemoteNotFound => "problem-remote-not-found",
        Problem::NoUpstream => "problem-no-upstream",
        Problem::NoRemote => "problem-no-remote",
        Problem::PushRejected => "problem-push-rejected",
        Problem::PullDiverged => "problem-pull-diverged",
        Problem::DirtyTree => "problem-dirty",
        Problem::Detached => "problem-detached",
        Problem::Unknown => "problem-unknown",
    }
}

/// git's original text, hidden behind a toggle.
pub struct RawText {
    text: SharedString,
    open: bool,
    scroll: ScrollHandle,
    /// The text came from `gh` or `glab`, not git.
    tool: bool,
}

impl RawText {
    pub fn new(text: String, open: bool) -> Self {
        Self {
            text: strip_ansi(text.trim()).into(),
            open,
            scroll: ScrollHandle::new(),
            tool: false,
        }
    }

    /// The words of `gh` or `glab`.
    pub fn from_tool(text: String, open: bool) -> Self {
        Self {
            tool: true,
            ..Self::new(text, open)
        }
    }
}

impl Render for RawText {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let (muted, muted_fg, border, mono) = (
            theme.muted,
            theme.muted_foreground,
            theme.border,
            theme.mono_font_family.clone(),
        );
        let label = t(
            cx,
            match (self.open, self.tool) {
                (true, false) => "hide-raw",
                (false, false) => "show-raw",
                (true, true) => "hide-raw-tool",
                (false, true) => "show-raw-tool",
            },
        );
        v_flex()
            .gap_2()
            .child(
                h_flex().child(
                    Button::new("raw-toggle")
                        .link()
                        .xsmall()
                        .label(label)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.open = !this.open;
                            cx.notify();
                        })),
                ),
            )
            .when(self.open, |d| {
                d.child(
                    div()
                        .relative()
                        .max_h(px(220.0))
                        .rounded_md()
                        .border_1()
                        .border_color(border)
                        .bg(muted)
                        .child(
                            div()
                                .id("raw-text")
                                .max_h(px(220.0))
                                .overflow_y_scroll()
                                .track_scroll(&self.scroll)
                                .p_2()
                                .font_family(mono)
                                .text_xs()
                                .text_color(muted_fg)
                                .whitespace_normal()
                                .children(
                                    self.text
                                        .lines()
                                        .map(|l| div().min_h(px(14.0)).child(l.to_string()))
                                        .collect::<Vec<_>>(),
                                ),
                        )
                        .smooth_scrollbar(&self.scroll),
                )
            })
    }
}

/// What went wrong, in plain words, for showing inside a form. Unknown
/// failures show git's own last lines.
pub fn explain_error(error: &Error, cx: &App) -> String {
    if let Error::Spawn(e) = error {
        return crate::state::ta(cx, "git-not-run", [("error", e.clone().into())]);
    }
    match problem::of(error) {
        Problem::Unknown => {
            let text = strip_ansi(&error.to_string());
            let lines: Vec<&str> = text
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .collect();
            let start = lines.len().saturating_sub(3);
            lines[start..].join("\n")
        }
        problem => t(cx, problem_text(&problem)),
    }
}

/// Explains a failed git operation: what went wrong in plain words, the
/// files involved, and git's own text on request.
pub fn show_error(window: &mut Window, title: String, error: &Error, cx: &mut App) {
    let problem = problem::of(error);
    let raw_text = error.to_string();
    let mut explanation = t(cx, problem_text(&problem));
    let files = match &problem {
        Problem::LocalChanges(f) | Problem::UntrackedFiles(f) => f.clone(),
        _ => Vec::new(),
    };
    // A hook's output is the hook's own words: show its first lines.
    let hook_lines: Vec<String> = if problem == Problem::Hook {
        strip_ansi(&raw_text)
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .take(8)
            .map(str::to_string)
            .collect()
    } else {
        Vec::new()
    };
    if let Error::Spawn(e) = error {
        explanation = crate::state::ta(cx, "git-not-run", [("error", e.clone().into())]);
    }
    let raw = cx.new(|_| RawText::new(raw_text, problem == Problem::Unknown));
    let ok = t(cx, "ok");
    let files_label = t(cx, "files-affected");
    crate::glass::open_alert(window, cx, move |alert, _, cx| {
        let theme = cx.theme();
        let (muted_fg, fg) = (theme.muted_foreground, theme.foreground);
        alert
            .width(px(520.0))
            .title(SharedString::from(title.clone()))
            .description(SharedString::from(explanation.clone()))
            .when(!hook_lines.is_empty(), |d| {
                d.child(
                    v_flex()
                        .gap_0p5()
                        .text_sm()
                        .text_color(fg)
                        .children(hook_lines.iter().map(|l| div().child(l.clone()))),
                )
            })
            .when(!files.is_empty(), |d| {
                d.child(
                    v_flex()
                        .gap_0p5()
                        .text_sm()
                        .child(
                            div()
                                .text_xs()
                                .text_color(muted_fg)
                                .child(files_label.clone()),
                        )
                        .children(
                            files
                                .iter()
                                .take(12)
                                .map(|f| div().pl_2().child(format!("• {f}"))),
                        ),
                )
            })
            .child(raw.clone())
            .ok_text(ok.clone())
    });
}

/// Asks before doing something that cannot be undone. `danger` paints the
/// button red.
pub fn confirm(
    window: &mut Window,
    title: String,
    body: String,
    ok_label: String,
    danger: bool,
    cx: &mut App,
    on_ok: impl Fn(&mut Window, &mut App) + 'static,
) {
    let on_ok = Rc::new(on_ok);
    let cancel = t(cx, "cancel");
    crate::glass::open_alert(window, cx, move |alert, _, _| {
        let on_ok = on_ok.clone();
        alert
            .width(px(460.0))
            .title(SharedString::from(title.clone()))
            .description(SharedString::from(body.clone()))
            .confirm()
            .ok_text(ok_label.clone())
            .when(danger, |a| a.ok_variant(ButtonVariant::Danger))
            .cancel_text(cancel.clone())
            .on_ok(move |_, window, cx| {
                on_ok(window, cx);
                true
            })
    });
}

type Run = Rc<dyn Fn(&mut Window, &mut App)>;

/// One choice of [`choose`].
pub struct Choice {
    pub label: String,
    pub primary: bool,
    pub run: Run,
}

impl Choice {
    pub fn new(
        label: String,
        primary: bool,
        run: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            label,
            primary,
            run: Rc::new(run),
        }
    }
}

/// Asks the person to pick one of several ways to go on (or cancel).
pub fn choose(
    window: &mut Window,
    title: String,
    body: String,
    choices: Vec<Choice>,
    cx: &mut App,
) {
    use gpui_kit::component::dialog::DialogFooter;
    let cancel = t(cx, "cancel");
    let choices = Rc::new(choices);
    crate::glass::open_alert(window, cx, move |alert, _, _| {
        let mut footer = DialogFooter::new().child(
            Button::new("dialog-cancel")
                .outline()
                .label(cancel.clone())
                .on_click(|_, window, cx| window.close_dialog(cx)),
        );
        for (i, choice) in choices.iter().enumerate() {
            let run = choice.run.clone();
            let button = Button::new(("choice", i))
                .label(choice.label.clone())
                .on_click(move |_, window, cx| {
                    window.close_dialog(cx);
                    run(window, cx);
                });
            footer = footer.child(if choice.primary {
                button.primary()
            } else {
                button.outline()
            });
        }
        alert
            .width(px(500.0))
            .title(SharedString::from(title.clone()))
            .description(SharedString::from(body.clone()))
            .footer(footer)
    });
}

/// What a [`NameForm`] collected.
pub struct FormValues {
    pub name: String,
    pub checked: bool,
    pub message: String,
}

/// What a form's link does with the text typed so far.
pub type Link = Rc<dyn Fn(String, &mut Window, &mut App)>;

type Submit = Rc<dyn Fn(FormValues, &mut Window, &mut App)>;

/// A small form: a name, an optional checkbox and an optional message that
/// shows when the box is checked.
pub struct NameForm {
    context: Option<String>,
    name: Entity<InputState>,
    check: Option<String>,
    checked: bool,
    message: Option<Entity<TextareaState>>,
    /// Names already taken.
    existing: Vec<String>,
    /// Any text (or none) is fine: not a branch or tag name.
    free_text: bool,
    prefixes: Vec<String>,
    link: Option<(String, Link)>,
    /// Enter in the field and the dialog's own button can both submit.
    submitted: bool,
    error: Option<String>,
    on_submit: Submit,
    _subscriptions: Vec<Subscription>,
}

/// How to build a [`NameForm`].
pub struct FormSpec {
    pub title: String,
    pub ok_label: String,
    pub context: Option<String>,
    pub placeholder: String,
    pub value: String,
    pub check: Option<(String, bool)>,
    /// Placeholder of a message box shown while the box is checked.
    pub message: Option<String>,
    pub existing: Vec<String>,
    /// Accept any text, even empty (a stash message, for example).
    pub free_text: bool,
    /// What can go before the name (`fix/`), picked with a button; none
    /// shows no buttons.
    pub prefixes: Vec<String>,
    /// Another way to go on, shown as a link: it closes the form and gets
    /// what was typed.
    pub link: Option<(String, Link)>,
}

impl NameForm {
    /// Opens the form in a dialog; `on_submit` runs with valid values.
    pub fn open(
        spec: FormSpec,
        window: &mut Window,
        cx: &mut App,
        on_submit: impl Fn(FormValues, &mut Window, &mut App) + 'static,
    ) {
        let FormSpec {
            title,
            ok_label,
            context,
            placeholder,
            value,
            check,
            message,
            existing,
            free_text,
            prefixes,
            link,
        } = spec;
        let form = cx.new(|cx| {
            let name = cx.new(|cx| {
                let mut state = InputState::new(window, cx).placeholder(placeholder);
                state.set_value(value, window, cx);
                state
            });
            let message = message.map(|p| {
                cx.new(|cx| {
                    TextareaState::new(window, cx)
                        .auto_grow(2, 5)
                        .placeholder(p)
                })
            });
            let subscriptions = vec![cx.subscribe_in(
                &name,
                window,
                |this: &mut NameForm, _, event: &InputEvent, window, cx| match event {
                    InputEvent::PressEnter { .. } => {
                        if this.submit(window, cx) {
                            window.close_dialog(cx);
                        }
                    }
                    InputEvent::Change => {
                        this.error = None;
                        cx.notify();
                    }
                    _ => {}
                },
            )];
            let (check, checked) = match check {
                Some((label, on)) => (Some(label), on),
                None => (None, false),
            };
            NameForm {
                context,
                name,
                check,
                checked,
                message,
                existing,
                free_text,
                prefixes,
                link,
                submitted: false,
                error: None,
                on_submit: Rc::new(on_submit),
                _subscriptions: subscriptions,
            }
        });
        let cancel = t(cx, "cancel");
        let first = Cell::new(true);
        crate::glass::open_alert(window, cx, move |alert, window, cx| {
            if first.replace(false) {
                let input = form.read(cx).name.clone();
                input.update(cx, |s, cx| s.focus(window, cx));
            }
            let form_ok = form.clone();
            alert
                .width(px(460.0))
                .title(SharedString::from(title.clone()))
                .child(form.clone())
                .confirm()
                .ok_text(ok_label.clone())
                .cancel_text(cancel.clone())
                .on_ok(move |_, window, cx| form_ok.update(cx, |f, cx| f.submit(window, cx)))
        });
    }

    /// Checks the values and runs the action. Returns whether the dialog
    /// can close.
    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.submitted {
            return true;
        }
        let name = self.name.read(cx).value().trim().to_string();
        let error = if self.free_text {
            None
        } else if name.is_empty() {
            Some("name-empty")
        } else if !rumbo_core::write::valid_ref_name(&name) {
            Some("name-invalid")
        } else if self.existing.contains(&name) {
            Some("name-exists")
        } else {
            None
        };
        if let Some(id) = error {
            self.error = Some(t(cx, id));
            cx.notify();
            return false;
        }
        let message = self
            .message
            .as_ref()
            .filter(|_| self.checked)
            .map(|m| m.read(cx).value().to_string())
            .unwrap_or_default();
        let values = FormValues {
            name,
            checked: self.checked,
            message,
        };
        self.submitted = true;
        (self.on_submit.clone())(values, window, cx);
        true
    }
}

impl NameForm {
    /// The buttons that put a prefix before the name; the one on is the one
    /// the name has.
    fn render_prefixes(&self, cx: &mut Context<Self>) -> Div {
        let typed = self.name.read(cx).value();
        let (current, _) = split_prefix(&typed, &self.prefixes);
        let weak = cx.entity().downgrade();
        let pick = move |prefix: String, window: &mut Window, cx: &mut App| {
            weak.update(cx, |this, cx| {
                let typed = this.name.read(cx).value();
                let name = with_prefix(typed.trim(), &prefix, &this.prefixes);
                this.error = None;
                this.name.update(cx, |s, cx| {
                    s.set_value(name, window, cx);
                    s.focus(window, cx);
                });
                cx.notify();
            })
            .ok();
        };
        crate::branch_prefix::picker(&self.prefixes, current, false, pick, cx)
    }
}

impl Render for NameForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let (muted_fg, danger) = (theme.muted_foreground, theme.danger);
        let show_message = self.checked && self.message.is_some();
        v_flex()
            .gap_3()
            .pt_1()
            .when_some(self.context.clone(), |d, c| {
                d.child(div().text_sm().text_color(muted_fg).child(c))
            })
            .when(!self.prefixes.is_empty(), |d| {
                d.child(self.render_prefixes(cx))
            })
            .child(Input::new(&self.name))
            .when_some(self.error.clone(), |d, e| {
                d.child(div().text_xs().text_color(danger).child(e))
            })
            .when_some(self.check.clone(), |d, label| {
                d.child(
                    Checkbox::new("form-check")
                        .small()
                        .checked(self.checked)
                        .label(label)
                        .on_click(cx.listener(|this, checked: &bool, _, cx| {
                            this.checked = *checked;
                            cx.notify();
                        })),
                )
            })
            .when(show_message, |d| {
                d.when_some(self.message.as_ref(), |d, m| d.child(Textarea::new(m)))
            })
            .when_some(self.link.clone(), |d, (label, run)| {
                d.child(
                    h_flex().child(
                        Button::new("form-link")
                            .link()
                            .xsmall()
                            .label(label)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                let typed = this.name.read(cx).value().to_string();
                                this.submitted = true;
                                window.close_dialog(cx);
                                run(typed, window, cx);
                            })),
                    ),
                )
            })
            .child(h_flex())
    }
}
