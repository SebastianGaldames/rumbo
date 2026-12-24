//! The task board, over the whole window: the columns of a Jira board with
//! their cards, side by side or as one table (Jira's list). Dragging a card to another column
//! (or its menu) moves it in Jira at once, without asking. Jira is read when the board opens, when
//! another board is chosen and on reload.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::{ContextMenuExt as _, DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::skeleton::Skeleton;
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, IconName, Sizable as _, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use rumbo_core::account::AccountError;
use rumbo_core::jira::{Board, BoardCards, Card, Login, Moved, Stage};

use crate::jira_account::explain;
use crate::ops::{notify_info, notify_ok};
use crate::smooth::SmoothScroll as _;
use crate::state::{settings, t, ta, update_settings};
use crate::task_delete::{self, Done};
use crate::task_form::{TaskForm, TaskSpec};
use crate::theme::{author_color, base_blue, initials};
use gpui_kit::component::scroll::ScrollableElement as _;

const COLUMN_WIDTH: f32 = 280.0;

pub enum BoardEvent {
    Close,
    /// Make a branch for this card in the repository that was showing.
    Branch(Card),
    /// This card was just made: make its branch there too.
    Created(Card, String),
    /// Ask how to delete this card: the repository that was showing may
    /// have its branch.
    Delete(Card),
}

impl EventEmitter<BoardEvent> for BoardView {}

enum State {
    Loading,
    Ready(Rc<BoardCards>),
    Failed(String),
}

pub struct BoardView {
    /// The folder whose Jira this is, and its name.
    place: PathBuf,
    place_name: String,
    login: Login,
    /// The repository that was showing, for "create branch".
    repo: Option<String>,
    boards: Vec<Board>,
    current: Option<Board>,
    state: State,
    /// Reading again with the cards still showing.
    reading: bool,
    /// The cards being moved in Jira.
    moving: Vec<String>,
    generation: u64,
    focus: FocusHandle,
    scroll: ScrollHandle,
    list_scroll: ScrollHandle,
    /// What the table is sorted by, and whether from last to first.
    sort: (Field, bool),
}

/// A card being dragged.
struct DraggedCard {
    card: Card,
    from: usize,
}

struct CardChip(String);

impl Render for CardChip {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        div()
            .px_3()
            .py_2()
            .max_w(px(COLUMN_WIDTH))
            .rounded_md()
            .border_1()
            .border_color(base_blue(theme.is_dark()))
            .bg(theme.popover)
            .shadow_lg()
            .text_sm()
            .truncate()
            .child(self.0.clone())
    }
}

/// The columns a card can be moved to, with their place. A column without
/// statuses cannot take cards.
fn targets(data: &BoardCards) -> Rc<Vec<(usize, String)>> {
    Rc::new(
        data.columns
            .iter()
            .enumerate()
            .filter(|(_, c)| !c.statuses.is_empty())
            .map(|(i, c)| (i, c.name.clone()))
            .collect(),
    )
}

/// A column of the table view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Field {
    Kind,
    Key,
    Title,
    Status,
    Who,
    Due,
    Priority,
    Updated,
}

impl Field {
    const ALL: [Self; 8] = [
        Self::Kind,
        Self::Key,
        Self::Title,
        Self::Status,
        Self::Who,
        Self::Due,
        Self::Priority,
        Self::Updated,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::Kind => "board-field-kind",
            Self::Key => "board-field-key",
            Self::Title => "board-field-title",
            Self::Status => "board-field-status",
            Self::Who => "board-field-who",
            Self::Due => "board-field-due",
            Self::Priority => "board-field-priority",
            Self::Updated => "board-field-updated",
        }
    }
}

/// A cell as wide as its column: the title takes what is left.
fn cell(field: Field) -> Div {
    let width = match field {
        Field::Title => return div().flex_1().min_w_0(),
        Field::Kind => 80.0,
        Field::Key => 76.0,
        Field::Status => 140.0,
        Field::Who => 150.0,
        Field::Due | Field::Priority | Field::Updated => 90.0,
    };
    div().flex_none().w(px(width))
}

fn sort_cards(cards: &mut [(usize, &Card)], by: Field) {
    // `WEB-9` goes before `WEB-10`.
    let key = |c: &Card| {
        let (project, number) = c.key.rsplit_once('-').unwrap_or((&c.key, ""));
        (project.to_string(), number.parse::<u64>().unwrap_or(0))
    };
    let text = |s: &str| s.to_lowercase();
    // Cards without a value go last.
    let maybe = |s: &Option<String>| (s.is_none(), s.as_deref().map(text));
    cards.sort_by_key(|(_, c)| key(c));
    match by {
        Field::Key => {}
        Field::Kind => cards.sort_by_key(|(_, c)| text(&c.kind)),
        Field::Title => cards.sort_by_key(|(_, c)| text(&c.title)),
        Field::Status => cards.sort_by_key(|(i, _)| *i),
        Field::Who => cards.sort_by_key(|(_, c)| maybe(&c.assignee)),
        Field::Due => cards.sort_by_key(|(_, c)| maybe(&c.due)),
        Field::Priority => cards.sort_by_key(|(_, c)| maybe(&c.priority)),
        Field::Updated => cards.sort_by_key(|(_, c)| maybe(&c.updated)),
    }
}

/// A dot in the color of how far along a card is.
pub fn stage_color(stage: Stage, cx: &App) -> Hsla {
    match stage {
        Stage::ToDo => cx.theme().muted_foreground,
        Stage::Doing => base_blue(cx.theme().is_dark()),
        Stage::Done => cx.theme().success,
    }
}

impl BoardView {
    pub fn new(place: PathBuf, place_name: String, login: Login, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            place,
            place_name,
            login,
            repo: None,
            boards: Vec::new(),
            current: None,
            state: State::Loading,
            reading: false,
            moving: Vec::new(),
            generation: 0,
            focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            list_scroll: ScrollHandle::new(),
            sort: (Field::Key, false),
        };
        this.load(cx);
        this
    }

    /// Whether this is the board of that folder with that Jira.
    pub fn is_of(&self, place: &Path, login: &Login) -> bool {
        self.place == place && self.login == *login
    }

    pub fn show_for(&mut self, repo: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.repo = repo;
        window.focus(&self.focus, cx);
        // Cards may have changed since it was last open.
        if !self.reading {
            self.load(cx);
        }
        cx.notify();
    }

    /// Reads the list of boards again, then the one showing.
    pub fn load(&mut self, cx: &mut Context<Self>) {
        let wanted = self
            .current
            .as_ref()
            .map(|b| b.id)
            .or_else(|| settings(cx).jira_link(&self.place)?.board);
        self.read(cx, move |login| {
            let boards = login.boards()?;
            let current = boards
                .iter()
                .find(|b| Some(b.id) == wanted)
                .or(boards.first())
                .cloned();
            let cards = match &current {
                Some(b) => login.board_cards(b)?,
                None => BoardCards {
                    columns: Vec::new(),
                    more: false,
                },
            };
            Ok((Some((boards, current)), cards))
        });
    }

    fn choose(&mut self, board: Board, cx: &mut Context<Self>) {
        if self.current.as_ref() == Some(&board) {
            return;
        }
        let id = board.id;
        if let Some(mut link) = settings(cx).jira_link(&self.place).cloned() {
            link.board = Some(id);
            update_settings(cx, |s| s.set_jira_link(link));
        }
        self.current = Some(board);
        self.state = State::Loading;
        self.read_cards(cx);
    }

    pub fn read_cards(&mut self, cx: &mut Context<Self>) {
        let Some(board) = self.current.clone() else {
            return self.load(cx);
        };
        self.read(cx, move |login| Ok((None, login.board_cards(&board)?)));
    }

    #[allow(clippy::type_complexity)]
    fn read(
        &mut self,
        cx: &mut Context<Self>,
        work: impl FnOnce(
            &Login,
        )
            -> Result<(Option<(Vec<Board>, Option<Board>)>, BoardCards), AccountError>
        + Send
        + 'static,
    ) {
        self.generation += 1;
        let generation = self.generation;
        self.reading = true;
        if !matches!(self.state, State::Ready(_)) {
            self.state = State::Loading;
        }
        let login = self.login.clone();
        let task = cx.background_executor().spawn(async move { work(&login) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                // Another read started meanwhile: only the last counts.
                if this.generation != generation {
                    return;
                }
                this.reading = false;
                match result {
                    Ok((boards, cards)) => {
                        if let Some((boards, current)) = boards {
                            this.boards = boards;
                            this.current = current;
                        }
                        this.state = State::Ready(Rc::new(cards));
                    }
                    Err(e) => this.state = State::Failed(explain(&e, cx)),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Asks for a new card, for a column when `column` is one.
    fn new_card(&mut self, column: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let column = match (&self.state, column) {
            (State::Ready(data), Some(i)) => data
                .columns
                .get(i)
                .map(|c| (c.name.clone(), c.statuses.clone())),
            _ => None,
        };
        let spec = TaskSpec {
            login: self.login.clone(),
            title: String::new(),
            project: self.current.as_ref().and_then(|b| b.project.clone()),
            column,
            branch: self.repo.clone().map(|r| (r, false)),
            prefix: None,
        };
        let weak = cx.entity().downgrade();
        TaskForm::open(spec, window, cx, move |card, branch, window, cx| {
            weak.update(cx, |this, cx| {
                this.read_cards(cx);
                if let Some(prefix) = branch {
                    cx.emit(BoardEvent::Created(card, prefix));
                } else {
                    let args = [("key", card.key.into())];
                    notify_ok(window, ta(cx, "task-created", args), cx);
                }
            })
            .ok();
        });
    }

    /// Asks, then deletes a card in Jira.
    fn delete_card(&mut self, card: Card, window: &mut Window, cx: &mut Context<Self>) {
        if self.repo.is_some() {
            return cx.emit(BoardEvent::Delete(card));
        }
        let done = Self::read_again(cx.entity().downgrade());
        task_delete::ask(self.login.clone(), card.key, card.title, done, window, cx);
    }

    /// Reads the cards again after a deletion.
    pub fn read_again(board: WeakEntity<Self>) -> Done {
        Rc::new(move |_, cx| {
            board.update(cx, |this, cx| this.read_cards(cx)).ok();
        })
    }

    /// Moves a card to a column, here at once and in Jira; when Jira says
    /// no, reading again puts it back.
    fn move_card(&mut self, card: Card, to: usize, window: &mut Window, cx: &mut Context<Self>) {
        let State::Ready(data) = &mut self.state else {
            return;
        };
        let Some(column) = data.columns.get(to) else {
            return;
        };
        if self.moving.contains(&card.key) || column.statuses.contains(&card.status_id) {
            return;
        }
        let (name, statuses) = (column.name.clone(), column.statuses.clone());
        let Some(first) = statuses.first().cloned() else {
            return;
        };
        let data = Rc::make_mut(data);
        for column in &mut data.columns {
            column.cards.retain(|c| c.key != card.key);
        }
        let key = card.key.clone();
        data.columns[to].cards.insert(
            0,
            Card {
                status_id: first,
                status: name.clone(),
                ..card
            },
        );
        self.moving.push(key.clone());
        // A read under way has the card where it was.
        self.generation += 1;
        self.reading = false;
        cx.notify();
        let (login, k) = (self.login.clone(), key.clone());
        let task = cx
            .background_executor()
            .spawn(async move { login.move_to(&k, &statuses) });
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            this.update_in(cx, |this, window, cx| {
                this.moving.retain(|k| *k != key);
                let args = [("key", key.into()), ("column", name.into())];
                match result {
                    Ok(Moved::Done) => {}
                    Ok(Moved::NotAllowed) => {
                        notify_info(window, ta(cx, "board-move-not-allowed", args), cx)
                    }
                    Err(e) => notify_info(window, explain(&e, cx), cx),
                }
                // With others still on their way, the last one reads.
                if this.moving.is_empty() {
                    this.read_cards(cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    // Rendering.

    fn render_header(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let border = cx.theme().border;
        let weak = cx.entity().downgrade();
        let current = self.current.as_ref().map(|b| b.id);
        let boards = self.boards.clone();
        let url = match self.current.as_ref() {
            Some(Board {
                id,
                project: Some(p),
                ..
            }) => format!("{}/jira/software/projects/{p}/boards/{id}", self.login.site),
            _ => format!("{}/jira", self.login.site),
        };
        h_flex()
            .flex_none()
            .h(px(46.0))
            .px_3()
            .gap_2()
            .border_b_1()
            .border_color(border)
            .child(
                Button::new("board-back")
                    .ghost()
                    .small()
                    .icon(IconName::ArrowLeft)
                    .label(t(cx, "gh-back"))
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(BoardEvent::Close))),
            )
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(self.place_name.clone()),
            )
            .children(self.current.as_ref().map(|b| {
                Button::new("board-choose")
                    .outline()
                    .small()
                    .icon(Icon::new(crate::icons::TASKS))
                    .label(b.name.clone())
                    .dropdown_caret(true)
                    .dropdown_menu(move |mut menu, _, _| {
                        for board in &boards {
                            let (weak, b) = (weak.clone(), board.clone());
                            menu = menu.item(
                                PopupMenuItem::new(board.name.clone())
                                    .checked(Some(board.id) == current)
                                    .on_click(move |_, _, cx| {
                                        let b = b.clone();
                                        weak.update(cx, |this, cx| this.choose(b, cx)).ok();
                                    }),
                            );
                        }
                        menu
                    })
            }))
            .child(self.render_view_switch(cx))
            .child(div().flex_1())
            .child(
                Button::new("board-new")
                    .primary()
                    .small()
                    .icon(IconName::Plus)
                    .label(t(cx, "task-new"))
                    .on_click(cx.listener(|this, _, window, cx| this.new_card(None, window, cx))),
            )
            .child(
                Button::new("board-reload")
                    .outline()
                    .small()
                    .icon(Icon::new(crate::icons::RELOAD))
                    .label(t(cx, "board-reload"))
                    .disabled(self.reading)
                    .on_click(cx.listener(|this, _, _, cx| this.load(cx))),
            )
            .child(
                Button::new("board-link")
                    .outline()
                    .small()
                    .icon(IconName::Settings)
                    .tooltip(t(cx, "jira-link-change-tip"))
                    .on_click(cx.listener(|this, _, window, cx| {
                        crate::jira_link::open(
                            this.place.clone(),
                            this.place_name.clone(),
                            window,
                            cx,
                        )
                    })),
            )
            .child(
                Button::new("board-open")
                    .outline()
                    .small()
                    .icon(Icon::new(crate::icons::BROWSER))
                    .label(t(cx, "jira-open-site"))
                    .on_click(move |_, _, cx| cx.open_url(&url)),
            )
    }

    /// Columns side by side, or a list.
    fn render_view_switch(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let tab = |icon: Icon, label: &str| {
            Tab::new()
                .prefix(div().pl_2().child(icon.xsmall()))
                .label(t(cx, label))
        };
        TabBar::new("board-view")
            .segmented()
            .small()
            .selected_index(usize::from(settings(cx).board_list))
            .child(tab(Icon::new(crate::icons::TASKS), "board-view-columns"))
            .child(tab(Icon::new(crate::icons::LIST), "board-view-list"))
            .on_click(cx.listener(|_, ix: &usize, _, cx| {
                let list = *ix == 1;
                update_settings(cx, |s| s.board_list = list);
                cx.notify();
            }))
    }

    /// The initials of who has the card.
    fn render_who(card: &Card, dark: bool) -> Option<AnyElement> {
        let name = card.assignee.clone()?;
        let tip = name.clone();
        Some(
            div()
                .id("who")
                .flex_none()
                .size(px(20.0))
                .rounded_full()
                .bg(author_color(&name, dark))
                .text_color(white())
                .text_size(px(9.0))
                .flex()
                .items_center()
                .justify_center()
                .child(initials(&name))
                .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
                .into_any_element(),
        )
    }

    fn render_card(
        &self,
        column: usize,
        card: &Card,
        columns: &Rc<Vec<(usize, String)>>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme();
        let (bg, border, muted_fg) = (theme.background, theme.border, theme.muted_foreground);
        let who = Self::render_who(card, theme.is_dark());
        let el = v_flex()
            .id(SharedString::from(card.key.clone()))
            .flex_none()
            .p_2p5()
            .gap_2()
            .rounded_md()
            .border_1()
            .border_color(border)
            .bg(crate::glass::reading(bg, cx))
            .child(div().text_sm().child(card.title.clone()))
            .child(
                h_flex()
                    .gap_1p5()
                    .text_xs()
                    .text_color(muted_fg)
                    .child(
                        div()
                            .flex_none()
                            .font_weight(FontWeight::MEDIUM)
                            .child(card.key.clone()),
                    )
                    .child(div().flex_1().min_w_0().truncate().child(card.kind.clone()))
                    .children(who),
            );
        self.with_actions(el, column, card, columns, cx)
    }

    /// Every card in one table, as Jira's list.
    fn render_list(&self, data: &BoardCards, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let (muted_fg, border, bg) = (theme.muted_foreground, theme.border, theme.sidebar);
        let targets = targets(data);
        let mut cards: Vec<(usize, &Card)> = data
            .columns
            .iter()
            .enumerate()
            .flat_map(|(i, c)| c.cards.iter().map(move |card| (i, card)))
            .collect();
        let (by, down) = self.sort;
        sort_cards(&mut cards, by);
        if down {
            cards.reverse();
        }
        let header = h_flex()
            .flex_none()
            .h(px(36.0))
            .px_3()
            .gap_3()
            .text_xs()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(muted_fg)
            .children(Field::ALL.map(|field| {
                let arrow = (by == field).then(|| {
                    Icon::new(if down {
                        IconName::ChevronDown
                    } else {
                        IconName::ChevronUp
                    })
                    .xsmall()
                });
                cell(field)
                    .id(field.label())
                    .cursor_pointer()
                    .child(
                        h_flex()
                            .gap_1()
                            .child(div().truncate().child(t(cx, field.label())))
                            .children(arrow),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.sort = (field, this.sort.0 == field && !this.sort.1);
                        cx.notify();
                    }))
            }));
        let empty = cards.is_empty();
        let rows: Vec<AnyElement> = cards
            .into_iter()
            .map(|(i, c)| self.render_row(i, c, &targets, cx))
            .collect();
        div()
            .size_full()
            .p_3()
            .child(
                v_flex()
                    .size_full()
                    .rounded_lg()
                    .border_1()
                    .border_color(border)
                    .bg(crate::glass::reading(bg, cx))
                    .overflow_hidden()
                    .child(header)
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .min_h_0()
                            .child(
                                div()
                                    .id("board-list")
                                    .size_full()
                                    .overflow_y_scroll()
                                    .track_scroll(&self.list_scroll)
                                    .children(rows)
                                    .when(empty, |d| {
                                        d.child(
                                            div()
                                                .p_3()
                                                .text_sm()
                                                .text_color(muted_fg)
                                                .child(t(cx, "board-list-empty")),
                                        )
                                    }),
                            )
                            .smooth_scrollbar(&self.list_scroll),
                    ),
            )
            .into_any_element()
    }

    /// A card as a row of the table.
    fn render_row(
        &self,
        column: usize,
        card: &Card,
        columns: &Rc<Vec<(usize, String)>>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme();
        let (border, muted_fg, fg) = (theme.border, theme.muted_foreground, theme.foreground);
        let color = stage_color(card.stage, cx);
        let who = Self::render_who(card, theme.is_dark());
        let weak = cx.entity().downgrade();
        let (menu_card, menu_columns) = (card.clone(), columns.clone());
        // The status is a button: choosing another moves the card.
        let status = Button::new(SharedString::from(format!("status-{}", card.key)))
            .outline()
            .xsmall()
            .label(card.status.clone())
            .text_color(color)
            .dropdown_caret(true)
            .dropdown_menu(move |mut menu, _, _| {
                for (i, name) in menu_columns.iter() {
                    let (i, weak, card) = (*i, weak.clone(), menu_card.clone());
                    menu = menu.item(
                        PopupMenuItem::new(name.clone())
                            .checked(i == column)
                            .on_click(move |_, window, cx| {
                                let card = card.clone();
                                weak.update(cx, |this, cx| this.move_card(card, i, window, cx))
                                    .ok();
                            }),
                    );
                }
                menu
            });
        let small = |field: Field, text: String| {
            cell(field)
                .truncate()
                .text_xs()
                .text_color(muted_fg)
                .child(text)
        };
        let day = |day: &Option<String>| {
            day.as_deref()
                .map(|d| crate::task_view::day_text(d, cx))
                .unwrap_or_default()
        };
        let el = h_flex()
            .id(SharedString::from(card.key.clone()))
            .flex_none()
            .h(px(38.0))
            .px_3()
            .gap_3()
            .border_t_1()
            .border_color(border)
            .child(small(Field::Kind, card.kind.clone()))
            .child(small(Field::Key, card.key.clone()).font_weight(FontWeight::MEDIUM))
            .child(
                cell(Field::Title)
                    .truncate()
                    .text_sm()
                    .text_color(fg)
                    .child(card.title.clone()),
            )
            .child(
                cell(Field::Status).child(
                    div()
                        .id("status")
                        // Its click is not the row's.
                        .on_click(|_, _, cx| cx.stop_propagation())
                        .child(status),
                ),
            )
            .child(
                cell(Field::Who).child(
                    h_flex()
                        .gap_1p5()
                        .text_xs()
                        .text_color(muted_fg)
                        .children(who)
                        .child(
                            div().min_w_0().truncate().child(
                                card.assignee
                                    .clone()
                                    .unwrap_or_else(|| t(cx, "task-unassigned")),
                            ),
                        ),
                ),
            )
            .child(small(Field::Due, day(&card.due)))
            .child(small(
                Field::Priority,
                card.priority.clone().unwrap_or_default(),
            ))
            .child(small(Field::Updated, day(&card.updated)));
        self.with_actions(el, column, card, columns, cx)
    }

    /// What a card does wherever it is drawn: opens, is dragged to
    /// another column, and its menu.
    fn with_actions(
        &self,
        el: Stateful<Div>,
        column: usize,
        card: &Card,
        columns: &Rc<Vec<(usize, String)>>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let hover = cx.theme().list_hover;
        let moving = self.moving.contains(&card.key);
        let url = card.url(&self.login.site);
        let weak = cx.entity().downgrade();
        let (menu_card, menu_url, repo, columns) =
            (card.clone(), url, self.repo.clone(), columns.clone());
        let (open_weak, login, key) = (weak.clone(), self.login.clone(), card.key.clone());
        el.cursor_pointer()
            .hover(move |s| s.bg(hover))
            .when(moving, |d| d.opacity(0.5))
            .on_click(move |_, window, cx| {
                let changed = Self::read_again(open_weak.clone());
                crate::task_view::open(login.clone(), key.clone(), changed, window, cx)
            })
            .on_drag(
                DraggedCard {
                    card: card.clone(),
                    from: column,
                },
                |d, _, _, cx| {
                    let label = format!("{} {}", d.card.key, d.card.title);
                    cx.new(|_| CardChip(label))
                },
            )
            .context_menu(move |mut menu, _, cx| {
                if let Some(repo) = &repo {
                    let (weak, card) = (weak.clone(), menu_card.clone());
                    menu = menu.item(
                        PopupMenuItem::new(ta(
                            cx,
                            "task-branch-in",
                            [("repo", repo.clone().into())],
                        ))
                        .icon(Icon::new(crate::icons::NEW_BRANCH))
                        .on_click(move |_, _, cx| {
                            let card = card.clone();
                            weak.update(cx, |_, cx| cx.emit(BoardEvent::Branch(card)))
                                .ok();
                        }),
                    );
                }
                let url = menu_url.clone();
                menu = menu
                    .item(
                        PopupMenuItem::new(t(cx, "task-open"))
                            .icon(Icon::new(crate::icons::BROWSER))
                            .on_click(move |_, _, cx| cx.open_url(&url)),
                    )
                    .separator();
                for (i, name) in columns.iter().filter(|(i, _)| *i != column) {
                    let (i, weak, card) = (*i, weak.clone(), menu_card.clone());
                    menu = menu.item(
                        PopupMenuItem::new(ta(
                            cx,
                            "board-move-to",
                            [("column", name.clone().into())],
                        ))
                        .on_click(move |_, window, cx| {
                            let card = card.clone();
                            weak.update(cx, |this, cx| this.move_card(card, i, window, cx))
                                .ok();
                        }),
                    );
                }
                let (weak, card) = (weak.clone(), menu_card.clone());
                menu.separator()
                    .item(PopupMenuItem::new(t(cx, "task-delete")).on_click(
                        move |_, window, cx| {
                            let card = card.clone();
                            weak.update(cx, |this, cx| this.delete_card(card, window, cx))
                                .ok();
                        },
                    ))
            })
            .into_any_element()
    }

    fn render_cards(&self, data: &BoardCards, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let (card_bg, border, muted_fg) = (theme.sidebar, theme.border, theme.muted_foreground);
        let accent = base_blue(theme.is_dark());
        let targets = targets(data);
        let columns: Vec<AnyElement> = data
            .columns
            .iter()
            .enumerate()
            .map(|(i, column)| {
                let takes = !column.statuses.is_empty();
                let cards: Vec<AnyElement> = column
                    .cards
                    .iter()
                    .map(|c| self.render_card(i, c, &targets, cx))
                    .collect();
                v_flex()
                    .id(("board-column", i))
                    .flex_none()
                    .w(px(COLUMN_WIDTH))
                    .h_full()
                    .rounded_lg()
                    .border_1()
                    .border_color(border)
                    .bg(crate::glass::reading(card_bg, cx))
                    .can_drop(move |any, _, _| {
                        takes
                            && any
                                .downcast_ref::<DraggedCard>()
                                .is_some_and(|d| d.from != i)
                    })
                    .drag_over::<DraggedCard>(move |s, _, _, _| {
                        s.bg(accent.opacity(0.12)).border_color(accent)
                    })
                    .on_drop(cx.listener(move |this, d: &DraggedCard, window, cx| {
                        this.move_card(d.card.clone(), i, window, cx)
                    }))
                    .child(
                        h_flex()
                            .flex_none()
                            .px_3()
                            .h(px(36.0))
                            .gap_2()
                            .text_xs()
                            .text_color(muted_fg)
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(column.name.clone()),
                            )
                            .child(column.cards.len().to_string())
                            .child(div().flex_1())
                            .when(takes, |d| {
                                d.child(
                                    Button::new(("board-new-in", i))
                                        .ghost()
                                        .xsmall()
                                        .icon(IconName::Plus)
                                        .tooltip(t(cx, "task-new"))
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.new_card(Some(i), window, cx)
                                        })),
                                )
                            }),
                    )
                    .child(
                        div().flex_1().min_h_0().child(
                            v_flex()
                                .id(("board-cards", i))
                                .size_full()
                                .overflow_y_scroll()
                                .px_2()
                                .pb_2()
                                .gap_2()
                                .children(cards),
                        ),
                    )
                    .into_any_element()
            })
            .collect();
        div()
            .relative()
            .size_full()
            .child(
                h_flex()
                    .id("board-columns")
                    .size_full()
                    .items_start()
                    .overflow_x_scroll()
                    .track_scroll(&self.scroll)
                    .p_3()
                    .gap_3()
                    .children(columns),
            )
            .horizontal_scrollbar(&self.scroll)
            .into_any_element()
    }
}

impl Render for BoardView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let (bg, muted_fg, danger, border) = (
            theme.background,
            theme.muted_foreground,
            theme.danger,
            theme.border,
        );
        let message = |text: String, color: Hsla| {
            v_flex()
                .size_full()
                .items_center()
                .justify_center()
                .p_8()
                .text_sm()
                .text_color(color)
                .child(text)
                .into_any_element()
        };
        let mut more = false;
        let body = match &self.state {
            State::Loading => h_flex()
                .size_full()
                .items_start()
                .p_3()
                .gap_3()
                .children((0..4).map(|i| {
                    v_flex()
                        .flex_none()
                        .w(px(COLUMN_WIDTH))
                        .p_2()
                        .gap_2()
                        .rounded_lg()
                        .border_1()
                        .border_color(border)
                        .child(Skeleton::new().h_3().w(px(90.0)).rounded_sm())
                        .children(
                            (0..4 - i).map(|_| Skeleton::new().h(px(64.0)).w_full().rounded_md()),
                        )
                }))
                .into_any_element(),
            State::Failed(e) => message(e.clone(), danger),
            State::Ready(_) if self.current.is_none() => message(t(cx, "board-none"), muted_fg),
            State::Ready(data) => {
                more = data.more;
                let data = data.clone();
                if settings(cx).board_list {
                    self.render_list(&data, cx)
                } else {
                    self.render_cards(&data, cx)
                }
            }
        };
        v_flex()
            .id("board")
            .key_context("Board")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|_, e: &KeyDownEvent, _, cx| {
                if e.keystroke.key == "escape" {
                    cx.emit(BoardEvent::Close);
                }
            }))
            .size_full()
            .bg(crate::glass::surface(bg, cx))
            .child(self.render_header(cx))
            .child(div().flex_1().min_h_0().child(body))
            .when(more, |d| {
                d.child(
                    div()
                        .flex_none()
                        .px_3()
                        .py_1()
                        .text_xs()
                        .text_color(muted_fg)
                        .child(t(cx, "board-more")),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use super::{Card, Field, Stage, sort_cards};

    #[test]
    fn sorts_the_table() {
        let card = |key: &str, due: Option<&str>| Card {
            key: key.into(),
            title: String::new(),
            kind: String::new(),
            status_id: String::new(),
            status: String::new(),
            stage: Stage::ToDo,
            assignee: None,
            priority: None,
            due: due.map(str::to_string),
            updated: None,
        };
        let all = [
            card("WEB-10", None),
            card("WEB-9", Some("2026-02-01")),
            card("API-11", Some("2026-01-01")),
        ];
        let sorted = |by| {
            let mut cards: Vec<(usize, &Card)> = all.iter().map(|c| (0, c)).collect();
            sort_cards(&mut cards, by);
            cards.iter().map(|(_, c)| c.key.clone()).collect::<Vec<_>>()
        };
        assert_eq!(sorted(Field::Key), ["API-11", "WEB-9", "WEB-10"]);
        assert_eq!(sorted(Field::Due), ["API-11", "WEB-9", "WEB-10"]);
    }
}
