//! "What I understood" (`ConceptCard.jsx`): the assistant's reading of a
//! write-shaped request, its confidence, and the terms it defined. Open above the
//! composer while the turn runs, collapsed on the finished reply.

use crate::ui::Pressable;
use std::sync::LazyLock;

use regex::Regex;
use rune::{El, col, row, text};
use serde_json::Value;

use crate::app::App;
use crate::theme::Theme;
use crate::ui;

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Concept {
    pub concept: String,
    /// 0 to 1.
    pub confidence: f64,
    pub terms: Vec<(String, String)>,
}

/// `WRITE_HINT` in ChatPanel.jsx: a request that looks like a document pays for the readout.
static WRITE_HINT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(write|draft|compose|rewrite|revise|expand|thesis|dissertation|paper|essay|report|chapter|proposal|minutes)\b")
        .expect("write hint")
});

pub fn wanted(prompt: &str) -> bool {
    WRITE_HINT.is_match(prompt)
}

/// The `/concept` reply as the card reads it; `None` without a concept sentence.
pub fn parse(payload: &Value) -> Option<Concept> {
    let text = |v: &Value| match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    };
    let concept = text(&payload["concept"]).trim().to_string();
    if concept.is_empty() {
        return None;
    }
    let confidence = match &payload["confidence"] {
        Value::Number(n) => n.as_f64().unwrap_or(0.0),
        Value::String(s) => s.trim().parse().unwrap_or(0.0),
        Value::Bool(b) => f64::from(u8::from(*b)),
        _ => 0.0,
    };
    let terms = payload["terms"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|t| (text(&t["term"]), text(&t["definition"])))
        .filter(|(term, definition)| !term.is_empty() && !definition.is_empty())
        .collect();
    Some(Concept { concept, confidence: if confidence.is_finite() { confidence.clamp(0.0, 1.0) } else { 0.0 }, terms })
}

/// The summary row's press on a finished reply's card.
pub type Toggle = Box<dyn Fn(&mut App)>;

/// The card; `toggle` is `None` for the pending card, which stays open.
pub fn card(t: &Theme, key: &str, c: &Concept, open: bool, toggle: Option<Toggle>) -> El {
    let mut summary = row()
        .key(format!("{key}-summary"))
        .w_full()
        .gap(8.0)
        .justify_between()
        .child(
            text(if open { "▾ What I understood" } else { "▸ What I understood" })
                .font(ui::SMALL)
                .color(t.text2)
                .truncate(),
        )
        .child(text(format!("{}%", (c.confidence * 100.0).round())).font(ui::SMALL).color(t.text3));
    if let Some(toggle) = toggle {
        summary = summary
            .role("button")
            .label("What I understood")
            .expanded(open)
            .focusable(true)
            .hover(t.hover)
            .focus_ring(2.0, 1.0, t.focus)
            .pressable_app(move |app: &mut App| toggle(app));
    }
    let mut card = col()
        .key(key.to_string())
        .w_full()
        .gap(4.0)
        .px(10.0)
        .py(8.0)
        .radius(10.0)
        .fill(t.hover)
        .border(1.0, t.border)
        .child(summary);
    if !open {
        return card;
    }
    card = card.child(text(c.concept.clone()).font(ui::BODY).color(t.text1).wrap().selectable(true));
    if c.terms.is_empty() {
        return card.child(text("No terms were defined from this text.").font(ui::SMALL).color(t.text2).wrap());
    }
    for (term, definition) in &c.terms {
        card = card.child(
            row()
                .w_full()
                .gap(10.0)
                .py(5.0)
                .border_sides([1.0, 0.0, 0.0, 0.0], t.border)
                .child(col().grow(0.38).min_w(0.0).child(text(term.clone()).font(ui::SMALL).color(t.text1).wrap()))
                .child(
                    col().grow(0.62).min_w(0.0).child(text(definition.clone()).font(ui::SMALL).color(t.text2).wrap()),
                ),
        );
    }
    card
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn only_write_shaped_requests_ask_for_a_readout() {
        assert!(wanted("Draft the intro"));
        assert!(wanted("an ESSAY on tides"));
        assert!(!wanted("What does this paragraph say?"));
        assert!(!wanted("rewriting"), "a whole word, as \\b in the web regex");
    }

    #[test]
    fn the_card_keeps_defined_terms_and_bounds_the_confidence() {
        let c = parse(
            &json!({"concept": " Tidal bands ", "confidence": "1.7", "terms": [{"term": "Band", "definition": "A strip"}, {"term": "Empty"}]}),
        );
        assert_eq!(
            c,
            Some(Concept {
                concept: "Tidal bands".into(),
                confidence: 1.0,
                terms: vec![("Band".into(), "A strip".into())]
            })
        );
        assert_eq!(parse(&json!({"concept": "  ", "confidence": 0.5})), None);
        assert_eq!(parse(&json!({"concept": "x", "confidence": "high"})).map(|c| c.confidence), Some(0.0));
    }
}
