//! The frame every guided modal shares: a heading with its mark, numbered steps that fill
//! in as they are done, the step's body, and Back / Cancel / Continue. Keys derive from
//! one prefix: `{key}`, `{key}-title`, `{key}-steps`, `{key}-step-N`, `{key}-close`,
//! `{key}-back`, `{key}-cancel`, `{key}-next`, `{key}-scrim`.

use rune::{Color, El, col, el, row, text};

use crate::app::App;
use crate::theme::Theme;
use crate::ui::{self, Pressable};

pub struct Wizard<'a> {
    pub key: &'a str,
    pub title: String,
    pub subtitle: String,
    pub mark: El,
    pub steps: &'a [&'a str],
    pub at: usize,
    pub busy: bool,
    /// The last step's button.
    pub finish: &'a str,
    /// Lets the steps be visited in any order, for something already saved.
    pub free: bool,
    pub width: f32,
}

pub struct Actions {
    pub back: fn(&mut App),
    pub next: fn(&mut App),
    pub close: fn(&mut App),
    pub goto: fn(&mut App, usize),
}

pub fn icon_mark(t: &Theme, icon: &'static rune::Icon, hue: Color) -> El {
    row()
        .size(44.0, 44.0)
        .center()
        .radius(12.0)
        .fill(hue.alpha(if t.dark { 0.28 } else { 0.14 }))
        .a11y_hidden()
        .child(rune::icon(icon, 22.0).color(hue))
}

fn steps(t: &Theme, w: &Wizard, goto: fn(&mut App, usize)) -> El {
    let mut bar = row().key(format!("{}-steps", w.key)).role("list").label("Steps").w_full().gap(8.0).center_y();
    let total = w.steps.len();
    for (i, name) in w.steps.iter().enumerate() {
        let (done, now) = (i < w.at, i == w.at);
        if i > 0 {
            bar = bar.child(
                el().grow(1.0)
                    .min_w(8.0)
                    .h(2.0)
                    .radius(1.0)
                    .fill(if i <= w.at { t.accent } else { t.border })
                    .a11y_hidden(),
            );
        }
        let state = if now {
            ", current"
        } else if done {
            ", done"
        } else {
            ""
        };
        let mut step = row()
            .key(format!("{}-step-{i}", w.key))
            .role(if w.free { "button" } else { "listitem" })
            .label(format!("Step {} of {total}: {name}{state}", i + 1))
            .gap(8.0)
            .center_y()
            .radius(14.0)
            .child(
                row()
                    .size(24.0, 24.0)
                    .center()
                    .radius(12.0)
                    .fill(if done || now { t.accent } else { t.hover })
                    .a11y_hidden()
                    .child(if done {
                        rune::icon(&crate::icons::CHECK, 13.0).color(t.on_accent)
                    } else {
                        text((i + 1).to_string()).font(ui::SMALL).color(if now { t.on_accent } else { t.text3 })
                    }),
            )
            .child(text(name.to_string()).font(ui::LABEL).color(if now { t.text1 } else { t.text3 }).a11y_hidden());
        if w.free && !now {
            step = step
                .focusable(true)
                .hover(t.hover)
                .focus_ring(2.0, 1.0, t.focus)
                .pressable_app(move |app: &mut App| goto(app, i));
        }
        bar = bar.child(step);
    }
    bar
}

/// The modal: `body` for the current step, `extra` at the footer's start (a Remove, say).
pub fn view(t: &Theme, w: Wizard, body: El, extra: Option<El>, a: Actions) -> El {
    let key = w.key.to_string();
    let last = w.at + 1 >= w.steps.len();
    let Actions { back, next, close, goto } = a;
    let footer = row()
        .w_full()
        .gap(8.0)
        .center_y()
        .flex_wrap()
        .children(extra)
        .children((w.at > 0).then(|| ui::button(t, &format!("{key}-back"), "Back", move |app, _| back(app))))
        .child(el().grow(1.0))
        .child(ui::button(t, &format!("{key}-cancel"), "Cancel", move |app, _| close(app)))
        .child(if w.busy {
            ui::button(t, &format!("{key}-next"), "Saving…", |_, _| {})
        } else {
            ui::primary(t, &format!("{key}-next"), if last { w.finish } else { "Continue" }, move |app, _| next(app))
        });
    let steps = steps(t, &w, goto);
    let header = row()
        .w_full()
        .gap(14.0)
        .center_y()
        .child(w.mark)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(
                    text(w.title.clone())
                        .key(format!("{key}-title"))
                        .role("heading")
                        .font(ui::HEADING)
                        .color(t.text1)
                        .truncate(),
                )
                .child(text(w.subtitle).font(ui::SMALL).color(t.text3).wrap()),
        )
        .child(ui::icon_button(t, &format!("{key}-close"), &crate::icons::X, "Close", move |app, _| close(app)));
    let panel = col()
        .key(key.clone())
        .role("dialog")
        .label(w.title)
        .w_full()
        .max_w(w.width)
        .max_h_frac(1.0)
        .radius(14.0)
        .fill(t.main)
        .border(1.0, t.border_strong)
        .shadow(8.0, 32.0, Color::BLACK.alpha(if t.dark { 0.5 } else { 0.18 }))
        .clip_rounded(14.0)
        .modal(true, close)
        .child(
            col()
                .w_full()
                .px(24.0)
                .pt(24.0)
                .pb(14.0)
                .gap(18.0)
                .child(header)
                .children((w.steps.len() > 1).then_some(steps)),
        )
        .child(
            col()
                .key(format!("{key}-body"))
                .w_full()
                .shrink_by(1.0)
                .min_h(0.0)
                .px(24.0)
                .py(6.0)
                .scroll(rune::ScrollSpec { stick_bottom: false })
                .child(body),
        )
        .child(col().w_full().px(24.0).pt(10.0).pb(20.0).border_sides([1.0, 0.0, 0.0, 0.0], t.border).child(footer));
    col()
        .key(format!("{key}-scrim"))
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .padding(16.0)
        .center()
        .fill(t.scrim)
        .child(panel)
}

/// A labelled field block, as every guided step lays its inputs out.
pub fn labelled(t: &Theme, label: &str, hint: Option<&str>, body: El) -> El {
    col()
        .w_full()
        .gap(6.0)
        .child(text(label.to_string()).font(ui::LABEL).color(t.text1))
        .children(hint.map(|h| text(h.to_string()).font(ui::SMALL).color(t.text3).wrap()))
        .child(body)
}

pub fn summary(t: &Theme, label: &str, value: String) -> El {
    row()
        .w_full()
        .gap(12.0)
        .py(10.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], t.border)
        .child(text(label.to_string()).font(ui::SMALL).color(t.text3).w(96.0))
        .child(
            text(if value.trim().is_empty() { "None".to_string() } else { value })
                .font(ui::LABEL)
                .color(t.text1)
                .wrap_anywhere()
                .grow(1.0)
                .min_w(0.0),
        )
}
