//! A document's board: columns of cards for arranging ideas and research while writing.
//! Drag a card to another column or onto another card to move it, or use its arrows;
//! every change is saved as it happens.

use quill_core::workspace::{self, Board};
use rune::{El, TextEdit, col, el, row, text};
use rune_kit::{Kit, TextInput};

use crate::app::App;
use crate::ui;

/// The board open in the editor, with a field for a new card in each column.
pub struct State {
    pub document: String,
    pub board: Board,
    pub new_cards: Vec<TextEdit>,
    pub new_column: TextEdit,
}

/// What a dragged card carries: its id.
#[derive(Clone, Debug)]
struct CardDrag(String);

/// Loads `document`'s board, or its starting columns.
pub fn load(app: &App, document: &str) {
    let id = document.to_string();
    app.run(move |ctx| {
        let board = ctx.block(workspace::get_board(&ctx.pool, &id));
        Box::new(move |app: &mut App| match board {
            Ok(board) => {
                let new_cards = board.columns.iter().map(|_| TextEdit::new("")).collect();
                app.board = Some(State { document: id, board, new_cards, new_column: TextEdit::new("") });
            }
            Err(e) => app.toast(format!("Could not open the board: {e}"), true),
        })
    });
}

fn save(app: &mut App) {
    let Some(s) = &mut app.board else { return };
    s.new_cards.resize_with(s.board.columns.len(), || TextEdit::new(""));
    let (id, board) = (s.document.clone(), s.board.clone());
    app.run(move |ctx| {
        let saved = ctx.block(workspace::save_board(&ctx.pool, &id, &board));
        Box::new(move |app: &mut App| {
            if let Err(e) = saved {
                app.toast(format!("Could not save the board: {e}"), true);
            }
        })
    });
}

fn add_card(app: &mut App, column: usize) {
    let Some(s) = &mut app.board else { return };
    let Some(field) = s.new_cards.get_mut(column) else { return };
    let title = field.text.clone();
    *field = TextEdit::new("");
    if s.board.add_card(column, &title, "").is_some() {
        save(app);
    }
}

fn add_column(app: &mut App) {
    let Some(s) = &mut app.board else { return };
    let title = s.new_column.text.trim().to_string();
    s.new_column = TextEdit::new("");
    if title.is_empty() {
        return;
    }
    s.board.columns.push(workspace::Column { id: uuid_like(&title, s.board.columns.len()), title, cards: Vec::new() });
    save(app);
}

/// A column id: unique within the board, stable across saves.
fn uuid_like(title: &str, n: usize) -> String {
    format!("col-{n}-{}", title.to_lowercase().split_whitespace().collect::<Vec<_>>().join("-"))
}

fn move_card(app: &mut App, card: &str, column: usize, index: usize) {
    let Some(s) = &mut app.board else { return };
    if s.board.move_card(card, column, index) {
        save(app);
    }
}

fn step(app: &mut App, card: &str, by: isize) {
    let Some(s) = &app.board else { return };
    let Some((c, _)) = s.board.find(card) else { return };
    let to = c as isize + by;
    if to < 0 || to as usize >= s.board.columns.len() {
        return;
    }
    let end = s.board.columns[to as usize].cards.len();
    move_card(app, card, to as usize, end);
}

fn remove(app: &mut App, card: &str) {
    let Some(s) = &mut app.board else { return };
    if s.board.remove_card(card) {
        save(app);
    }
}

pub fn view(app: &App) -> El {
    let t = &app.theme;
    let k = Kit::neutral(t.dark);
    let Some(s) = &app.board else {
        return col().w_full().pt(80.0).items_center().child(text("Opening the board…").font(ui::SMALL).color(t.text3));
    };
    let last = s.board.columns.len().saturating_sub(1);
    let mut columns = row().key("board").w_full().gap(14.0).items_start();
    for (c, column) in s.board.columns.iter().enumerate() {
        let mut cards = col().key(format!("board-cards-{c}")).w_full().gap(8.0).min_h(60.0);
        for (i, card) in column.cards.iter().enumerate() {
            let (drag, left, right, gone) = (card.id.clone(), card.id.clone(), card.id.clone(), card.id.clone());
            cards = cards.child(
                col()
                    .key(format!("card-{}", card.id))
                    .role("listitem")
                    .label(card.title.clone())
                    .w_full()
                    .padding(12.0)
                    .gap(6.0)
                    .radius(8.0)
                    .fill(t.main)
                    .border(1.0, t.border)
                    .shadow(1.0, 4.0, rune::Color::BLACK.alpha(if t.dark { 0.3 } else { 0.06 }))
                    .drag_payload(CardDrag(drag))
                    .drag_preview_opacity(0.85)
                    .on_payload_drop_as::<App, CardDrag>(move |app, dragged, _, _| move_card(app, &dragged.0, c, i))
                    .child(text(card.title.clone()).font(ui::LABEL).color(t.text1).wrap())
                    .children(
                        (!card.note.is_empty()).then(|| text(card.note.clone()).font(ui::SMALL).color(t.text2).wrap()),
                    )
                    .child(
                        row()
                            .w_full()
                            .gap(2.0)
                            .child(el().grow(1.0))
                            .children((c > 0).then(|| {
                                ui::icon_button(
                                    t,
                                    &format!("card-left-{}", card.id),
                                    &crate::icons::CARET_LEFT,
                                    "Move to the previous column",
                                    move |app, _| step(app, &left, -1),
                                )
                            }))
                            .children((c < last).then(|| {
                                ui::icon_button(
                                    t,
                                    &format!("card-right-{}", card.id),
                                    &crate::icons::CARET_RIGHT,
                                    "Move to the next column",
                                    move |app, _| step(app, &right, 1),
                                )
                            }))
                            .child(ui::icon_button(
                                t,
                                &format!("card-remove-{}", card.id),
                                &crate::icons::X,
                                "Remove card",
                                move |app, _| remove(app, &gone),
                            )),
                    ),
            );
        }
        let count = column.cards.len();
        let field = s.new_cards.get(c).cloned().unwrap_or_default();
        columns = columns.child(
            col()
                .key(format!("board-column-{c}"))
                .role("list")
                .label(column.title.clone())
                .w(272.0)
                .padding(12.0)
                .gap(10.0)
                .radius(12.0)
                .fill(t.hover)
                .on_payload_drop_as::<App, CardDrag>(move |app, dragged, _, _| {
                    move_card(app, &dragged.0, c, usize::MAX)
                })
                .child(
                    row()
                        .w_full()
                        .center_y()
                        .gap(8.0)
                        .child(text(column.title.clone()).font(ui::LABEL).color(t.text1).grow(1.0).truncate())
                        .child(text(count.to_string()).font(ui::SMALL).color(t.text3)),
                )
                .child(cards)
                .child(
                    TextInput::new(&field)
                        .placeholder("Add a card")
                        .label(format!("Add a card to {}", column.title))
                        .width(None)
                        .on_edit(move |app: &mut App| {
                            let s = app.board.as_mut().expect("board");
                            s.new_cards.resize_with(s.board.columns.len(), || TextEdit::new(""));
                            &mut s.new_cards[c]
                        })
                        .on_submit(move |app: &mut App, _| add_card(app, c))
                        .build(&k)
                        .key(format!("board-new-{c}")),
                ),
        );
    }
    columns = columns.child(
        col().w(220.0).gap(8.0).child(
            TextInput::new(&s.new_column)
                .placeholder("Add a column")
                .label("Add a column")
                .width(None)
                .on_edit(|app: &mut App| &mut app.board.as_mut().expect("board").new_column)
                .on_submit(|app: &mut App, _| add_column(app))
                .build(&k)
                .key("board-new-column"),
        ),
    );
    col()
        .key("board-view")
        .w_full()
        .h_full()
        .padding(24.0)
        .gap(12.0)
        .child(
            text("Drag a card to move it, or use its arrows. Press Enter in a column's field to add a card.")
                .font(ui::SMALL)
                .color(t.text3),
        )
        .child(col().w_full().grow(1.0).min_h(0.0).scroll_x().child(columns))
}
