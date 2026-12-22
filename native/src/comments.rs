//! Comment threads (`comments/comments.js` and `CommentsDialog.jsx`): a
//! comment anchors to the text selected when the dialog opened, as a `comment`
//! mark with the thread's id in the body; the thread itself stays on this
//! machine. The web keeps threads in WebView storage, so native keeps its own
//! file per document under `comments/`.

use std::ops::Range;
use std::path::Path;

use rune::{El, TextEdit, col, row, text};
use rune_kit::{Kit, TextArea};
use serde::{Deserialize, Serialize};

use crate::app::App;
use crate::theme::Theme;
use crate::ui;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Comment {
    pub id: String,
    pub quote: String,
    pub text: String,
    pub at: i64,
}

/// What the dialog was opened on: the anchored field and its selected character ranges.
#[derive(Clone, Debug, PartialEq)]
pub struct Anchor {
    pub piece: usize,
    pub ranges: Vec<(usize, Range<usize>)>,
}

/// `listComments`: entries without text are dropped.
pub fn load(dir: &Path, id: &str) -> Vec<Comment> {
    crate::local::load(dir, "comments", id)
}

/// `addComment`: newest first, the quote trimmed to 280 characters.
pub fn add(list: &mut Vec<Comment>, id: String, quote: &str, text: &str, at: i64) {
    list.insert(0, Comment { id, quote: quote.trim().chars().take(280).collect(), text: text.trim().to_string(), at });
}

pub fn persist(app: &App, id: String, list: Vec<Comment>) {
    crate::local::persist(app, "comments", "Comments", id, list);
}

pub fn view(t: &Theme, k: &Kit, quote: &str, draft: &TextEdit, list: &[Comment]) -> El {
    let anchored = !quote.is_empty();
    let mut form = col().key("comment-form").w_full().gap(8.0);
    form = if anchored {
        form.child(
            text(quote.to_string())
                .key("comment-quote")
                .font(ui::BODY)
                .color(t.text2)
                .wrap()
                .pl(10.0)
                .border_sides([0.0, 0.0, 0.0, 2.0], t.border_strong),
        )
    } else {
        form.child(
            text("Select text in the document to comment on it.").key("comment-hint").font(ui::SMALL).color(t.text3),
        )
    };
    form = form
        .child(
            TextArea::new(draft)
                .placeholder("Write a comment")
                .label("Comment")
                .rows(3)
                .disabled(!anchored)
                .on_edit(|app: &mut App| &mut app.comment_draft)
                .build(k)
                .key("comment-text"),
        )
        .child(row().child(ui::primary(t, "comment-add", "Add comment", crate::editor::add_comment)));
    let mut threads = col().key("comment-list").role("list").label("Comment threads").w_full().gap(8.0);
    if list.is_empty() {
        threads = threads.child(text("No comments yet.").key("comment-none").font(ui::SMALL).color(t.text3));
    }
    for (i, c) in list.iter().enumerate() {
        let id = c.id.clone();
        let mut item = col()
            .key(format!("comment-{i}"))
            .role("listitem")
            .w_full()
            .gap(6.0)
            .padding(10.0)
            .radius(6.0)
            .border(1.0, t.border)
            .child(
                row()
                    .w_full()
                    .justify_between()
                    .center_y()
                    .child(text("Comment").font(ui::LABEL).color(t.text1))
                    .child(
                        ui::button(t, &format!("comment-delete-{i}"), "Delete", move |app, _| {
                            crate::editor::remove_comment(app, &id)
                        })
                        .label("Delete comment"),
                    ),
            );
        if !c.quote.is_empty() {
            item = item.child(
                text(c.quote.clone())
                    .font(ui::SMALL)
                    .color(t.text2)
                    .wrap()
                    .pl(10.0)
                    .border_sides([0.0, 0.0, 0.0, 2.0], t.border_strong),
            );
        }
        threads = threads.child(item.child(text(c.text.clone()).font(ui::BODY).color(t.text1).wrap().selectable(true)));
    }
    col()
        .w_full()
        .gap(14.0)
        .child(form)
        .child(threads)
        .child(text("Comments are stored on this computer.").font(ui::SMALL).color(t.text3))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comments_are_kept_as_add_comment_keeps_them() {
        let mut list = Vec::new();
        add(&mut list, "c1".into(), &format!("  {}  ", "q".repeat(300)), " First ", 1);
        add(&mut list, "c2".into(), "", "Second", 2);
        assert_eq!(list[0].id, "c2", "newest first");
        assert_eq!(list[1].quote.chars().count(), 280);
        assert_eq!(list[1].text, "First");
    }
}
