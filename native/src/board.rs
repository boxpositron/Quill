//! A document's board: columns of cards for arranging ideas and research while writing.
//! A card opens in a modal for its notes, link, colour and picture; drag it to another
//! column or onto another card to move it. Every change is saved as it happens.

use quill_core::workspace::{self, Board, Card};
use rune::{Color, El, TextEdit, col, el, row, text};
use rune_kit::{Kit, TextInput};

use crate::app::App;
use crate::theme::Theme;
use crate::ui::{self, Pressable};

pub struct State {
    pub document: String,
    pub board: Board,
    /// The new column's name while one is being added.
    pub new_column: Option<TextEdit>,
}

#[derive(Clone, Debug)]
struct CardDrag(String);

pub fn load(app: &App, document: &str) {
    let id = document.to_string();
    app.run(move |ctx| {
        let board = ctx.block(workspace::get_board(&ctx.pool, &id));
        Box::new(move |app: &mut App| match board {
            Ok(board) => app.board = Some(State { document: id, board, new_column: None }),
            Err(e) => app.toast(format!("Could not open the board: {e}"), true),
        })
    });
}

fn save(app: &mut App) {
    let Some(s) = &app.board else { return };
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

/// Saves a card from the modal into `column`, in place when it is already on the board.
pub fn put(app: &mut App, column: usize, card: Card) {
    let Some(s) = &mut app.board else { return };
    if s.board.put_card(column, card).is_some() {
        save(app);
    }
}

pub fn remove_card(app: &mut App, card: &str) {
    let Some(s) = &mut app.board else { return };
    if s.board.remove_card(card) {
        save(app);
    }
}

fn add_column(app: &mut App) {
    let Some(s) = &mut app.board else { return };
    let title = s.new_column.take().map(|t| t.text.trim().to_string()).unwrap_or_default();
    if s.board.add_column(&title, usize::MAX).is_some() {
        save(app);
    }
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

fn host(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    rest.split('/').next().unwrap_or(rest).trim_start_matches("www.").to_string()
}

fn card_view(app: &App, card: &Card, column: usize, index: usize, last: usize) -> El {
    let t = &app.theme;
    let tint = card.color.as_deref().and_then(crate::theme::css);
    let (open, drag, left, right) = (card.id.clone(), card.id.clone(), card.id.clone(), card.id.clone());
    let lift = Color::BLACK.alpha(if t.dark { 0.35 } else { 0.08 });
    let mut face = col().w_full().gap(6.0).padding(14.0);
    if let Some(c) = tint {
        face = face.child(el().w(28.0).h(5.0).radius(3.0).fill(c).a11y_hidden());
    }
    face = face.child(text(card.title.clone()).font(ui::LABEL).color(t.text1).wrap());
    if !card.note.trim().is_empty() {
        face = face.child(text(card.note.trim().to_string()).font(ui::SMALL).color(t.text2).wrap().max_lines(4));
    }
    let mut badges = row().gap(6.0).center_y().flex_wrap();
    let mut any = false;
    if !card.url.trim().is_empty() {
        any = true;
        badges = badges.child(
            row()
                .gap(4.0)
                .center_y()
                .px(7.0)
                .h(22.0)
                .radius(11.0)
                .fill(t.hover)
                .child(rune::icon(&crate::icons::LINK, 12.0).color(t.text2))
                .child(text(host(&card.url)).font(ui::SMALL).color(t.text2).truncate().max_w(150.0)),
        );
    }
    if any {
        face = face.child(badges.pt(2.0));
    }
    let mut body = col().w_full();
    if let Some(cover) = card.image.as_deref().and_then(|src| crate::cards::picture(app, src, None, 132.0, 0.0)) {
        body = body.child(cover);
    }
    body = body.child(face);
    col()
        .key(format!("card-{}", card.id))
        .role("button")
        .label(card.title.clone())
        .focusable(true)
        .w_full()
        .radius(12.0)
        .fill(t.main)
        .border(1.0, tint.map_or(t.border, |c| c.alpha(0.45)))
        .clip_rounded(12.0)
        .shadow(1.0, 3.0, lift)
        .hover_scale(1.015)
        .hover_border(tint.unwrap_or(t.border_strong))
        .press_scale(0.985)
        .focus_ring(2.0, 1.0, t.focus)
        .pressable_app(move |app: &mut App| crate::cards::edit_card(app, &open))
        .drag_payload(CardDrag(drag))
        .drag_preview_opacity(0.9)
        .on_payload_drop_as::<App, CardDrag>(move |app, dragged, _, _| move_card(app, &dragged.0, column, index))
        .child(body)
        .child(
            row()
                .key(format!("card-moves-{}", card.id))
                .w_full()
                .px(8.0)
                .pb(6.0)
                .gap(2.0)
                .child(el().grow(1.0))
                .children((column > 0).then(|| {
                    ui::icon_button(
                        t,
                        &format!("card-left-{}", card.id),
                        &crate::icons::CARET_LEFT,
                        "Move to the previous column",
                        move |app, _| step(app, &left, -1),
                    )
                }))
                .children((column < last).then(|| {
                    ui::icon_button(
                        t,
                        &format!("card-right-{}", card.id),
                        &crate::icons::CARET_RIGHT,
                        "Move to the next column",
                        move |app, _| step(app, &right, 1),
                    )
                })),
        )
}

fn column_view(app: &App, column: &workspace::Column, c: usize, last: usize) -> El {
    let t = &app.theme;
    let mut cards = col().key(format!("board-cards-{c}")).w_full().gap(10.0).min_h(24.0);
    for (i, card) in column.cards.iter().enumerate() {
        cards = cards.child(card_view(app, card, c, i, last));
    }
    if column.cards.is_empty() {
        cards = cards.child(
            col().w_full().py(18.0).items_center().child(text("Drop a card here").font(ui::SMALL).color(t.text3)),
        );
    }
    col()
        .key(format!("board-column-{c}"))
        .role("list")
        .label(column.title.clone())
        .w(284.0)
        .padding(12.0)
        .gap(12.0)
        .radius(14.0)
        .fill(t.hover)
        .on_payload_drop_as::<App, CardDrag>(move |app, dragged, _, _| move_card(app, &dragged.0, c, usize::MAX))
        .child(
            row()
                .w_full()
                .center_y()
                .gap(8.0)
                .pl(4.0)
                .child(text(column.title.clone()).font(ui::LABEL).color(t.text1).truncate().grow(1.0))
                .child(
                    text(column.cards.len().to_string())
                        .font(ui::SMALL)
                        .color(t.text2)
                        .px(8.0)
                        .radius(9.0)
                        .fill(t.main),
                )
                .child(ui::icon_button(
                    t,
                    &format!("board-add-{c}"),
                    &crate::icons::PLUS,
                    &format!("Add a card to {}", column.title),
                    move |app, _| crate::cards::new_card(app, c),
                )),
        )
        .child(cards)
        .child(
            row()
                .key(format!("board-new-{c}"))
                .role("button")
                .label(format!("Add a card to {}", column.title))
                .focusable(true)
                .w_full()
                .h(38.0)
                .px(10.0)
                .gap(8.0)
                .center_y()
                .radius(10.0)
                .hover(t.main)
                .press_scale(0.98)
                .focus_ring(2.0, 1.0, t.focus)
                .pressable_app(move |app: &mut App| crate::cards::new_card(app, c))
                .child(rune::icon(&crate::icons::PLUS, 15.0).color(t.text2).a11y_hidden())
                .child(text("Add card").font(ui::LABEL).color(t.text2).a11y_hidden()),
        )
}

fn new_column_tile(t: &Theme, adding: Option<&TextEdit>) -> El {
    let k = Kit::neutral(t.dark).with_fill_fields(true);
    let tile = col().key("board-new-column").w(240.0).radius(14.0).border(1.0, t.border_strong).border_dash(5.0, 4.0);
    match adding {
        Some(name) => tile
            .padding(12.0)
            .gap(8.0)
            .child(
                TextInput::new(name)
                    .placeholder("Column name")
                    .label("New column name")
                    .autofocus()
                    .on_edit(|app: &mut App| {
                        app.board.as_mut().and_then(|s| s.new_column.as_mut()).expect("adding a column")
                    })
                    .on_submit(|app: &mut App, _| add_column(app))
                    .build(&k)
                    .key("board-new-column-name"),
            )
            .child(
                row()
                    .gap(8.0)
                    .child(ui::primary(t, "board-new-column-add", "Add column", |app, _| add_column(app)))
                    .child(ui::button(t, "board-new-column-cancel", "Cancel", |app, _| {
                        if let Some(s) = app.board.as_mut() {
                            s.new_column = None;
                        }
                    })),
            ),
        None => tile
            .role("button")
            .label("Add a column")
            .focusable(true)
            .h(56.0)
            .center()
            .hover(t.hover)
            .press_scale(0.98)
            .focus_ring(2.0, 1.0, t.focus)
            .pressable_app(|app: &mut App| {
                if let Some(s) = app.board.as_mut() {
                    s.new_column = Some(TextEdit::new(""));
                }
            })
            .child(
                row()
                    .gap(8.0)
                    .center_y()
                    .a11y_hidden()
                    .child(rune::icon(&crate::icons::PLUS, 15.0).color(t.text2))
                    .child(text("Add column").font(ui::LABEL).color(t.text2)),
            ),
    }
}

pub fn view(app: &App) -> El {
    let t = &app.theme;
    let Some(s) = &app.board else {
        return col().w_full().pt(80.0).items_center().child(text("Opening the board…").font(ui::SMALL).color(t.text3));
    };
    let last = s.board.columns.len().saturating_sub(1);
    let mut columns = row().key("board").gap(16.0).items_start().pb(16.0);
    for (c, column) in s.board.columns.iter().enumerate() {
        columns = columns.child(column_view(app, column, c, last));
    }
    columns = columns.child(new_column_tile(t, s.new_column.as_ref()));
    col()
        .key("board-view")
        .w_full()
        .h_full()
        .padding(24.0)
        .gap(14.0)
        .child(
            text("Click a card to open it. Drag cards between columns to arrange them.").font(ui::SMALL).color(t.text3),
        )
        .child(col().w_full().grow(1.0).min_h(0.0).scroll_x().child(columns))
}
