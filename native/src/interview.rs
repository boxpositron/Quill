//! The clarifying questionnaire (`QuestionnaireCard` and `answerQuestionnaire` in
//! ChatPanel.jsx): one question at a time, numbered answers, a free-text
//! "Something else", Skip, and Next or Finish for a multi-select question. The
//! answers go back as an amendment to the request that asked for them.

use serde_json::Value;

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Question {
    pub header: String,
    pub question: String,
    pub multi: bool,
    /// Each option's label and description.
    pub options: Vec<(String, String)>,
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Card {
    pub questions: Vec<Question>,
    pub step: usize,
    chosen: Vec<Vec<String>>,
    custom: Vec<String>,
    /// Each question's header and answers, once sent.
    pub answers: Option<Vec<(String, Vec<String>)>>,
}

/// The `/questionnaire` reply as `questionnaire()` in store.js reads it.
pub fn parse(payload: &Value) -> Result<Vec<Question>, String> {
    if let Some(error) = payload.get("error").filter(|e| !e.is_null() && *e != false && *e != "") {
        return Err(error.as_str().map_or_else(|| error.to_string(), str::to_string));
    }
    let text = |v: &Value, key: &str| v[key].as_str().unwrap_or_default().to_string();
    let questions: Vec<Question> = payload["questions"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|q| Question {
            header: text(q, "header"),
            question: text(q, "question"),
            multi: q["multiSelect"] == true,
            options: q["options"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|o| (text(o, "label"), text(o, "description")))
                .collect(),
        })
        .collect();
    if questions.is_empty() {
        return Err("The assistant returned no questions.".into());
    }
    Ok(questions)
}

impl Card {
    pub fn new(questions: Vec<Question>) -> Card {
        let n = questions.len();
        Card { questions, step: 0, chosen: vec![Vec::new(); n], custom: vec![String::new(); n], answers: None }
    }

    pub fn current(&self) -> &Question {
        &self.questions[self.step.min(self.questions.len() - 1)]
    }

    pub fn chosen(&self) -> &[String] {
        &self.chosen[self.step]
    }

    /// Picks an option: a multi-select question toggles it, any other takes it and moves on.
    /// True when the card finished.
    pub fn choose(&mut self, label: &str) -> bool {
        let multi = self.current().multi;
        let list = &mut self.chosen[self.step];
        if multi {
            match list.iter().position(|l| l == label) {
                Some(at) => {
                    list.remove(at);
                }
                None => list.push(label.to_string()),
            }
            return false;
        }
        *list = vec![label.to_string()];
        self.advance(None)
    }

    /// Next question, or the answers when this was the last; `typed` is what the
    /// "Something else" row held. True when the card finished.
    pub fn advance(&mut self, typed: Option<&str>) -> bool {
        if let Some(typed) = typed {
            self.custom[self.step] = typed.to_string();
        }
        if self.step + 1 < self.questions.len() {
            self.step += 1;
            return false;
        }
        self.answers = Some(
            self.questions
                .iter()
                .enumerate()
                .map(|(i, q)| {
                    let mut picked = self.chosen[i].clone();
                    let typed = self.custom[i].trim();
                    if !typed.is_empty() {
                        picked.push(typed.to_string());
                    }
                    (q.header.clone(), picked)
                })
                .collect(),
        );
        true
    }
}

/// The follow-up turn: the original request with the answers under it, so they
/// amend the request instead of replacing it.
pub fn amendment(original: &str, answers: &[(String, Vec<String>)]) -> String {
    let lines: Vec<String> = answers
        .iter()
        .filter(|(_, picked)| !picked.is_empty())
        .map(|(header, picked)| format!("- {header}: {}", picked.join("; ")))
        .collect();
    let body = if lines.is_empty() {
        "Continue with the request as written; no further details.".to_string()
    } else {
        std::iter::once("Interview answers:".to_string()).chain(lines).collect::<Vec<_>>().join("\n")
    };
    if original.is_empty() { body } else { format!("{original}\n\n{body}") }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn questions() -> Vec<Question> {
        parse(&json!({"questions": [
            {"header": "Audience", "question": "Who reads it?", "options": [{"label": "General readers"}, {"label": "Specialists", "description": "Assumes the field"}]},
            {"header": "Sources", "question": "Which sources?", "multiSelect": true, "options": [{"label": "Survey"}, {"label": "Logbook"}]}
        ]}))
        .expect("questions")
    }

    #[test]
    fn a_reply_without_questions_or_with_an_error_is_refused() {
        assert_eq!(parse(&json!({"questions": []})), Err("The assistant returned no questions.".into()));
        assert_eq!(parse(&json!({"error": "model busy", "questions": []})), Err("model busy".into()));
        assert_eq!(questions()[1].options[0], ("Survey".into(), String::new()));
        assert!(questions()[1].multi && !questions()[0].multi);
    }

    #[test]
    fn single_answers_move_on_and_multi_answers_collect_with_typed_text() {
        let mut card = Card::new(questions());
        assert!(!card.choose("Specialists"));
        assert_eq!(card.step, 1);
        assert!(!card.choose("Survey"));
        assert!(!card.choose("Logbook"));
        assert!(!card.choose("Survey"), "a second press takes it back");
        assert!(card.advance(Some("  Diary ")));
        let answers = card.answers.clone().expect("finished");
        assert_eq!(
            answers,
            vec![
                ("Audience".into(), vec!["Specialists".into()]),
                ("Sources".into(), vec!["Logbook".into(), "Diary".into()])
            ]
        );
        assert_eq!(
            amendment("Write on tides", &answers),
            "Write on tides\n\nInterview answers:\n- Audience: Specialists\n- Sources: Logbook; Diary"
        );
    }

    #[test]
    fn skipping_everything_continues_as_written() {
        let mut card = Card::new(questions());
        assert!(!card.advance(None));
        assert!(card.advance(None));
        assert_eq!(
            amendment("Write on tides", card.answers.as_deref().unwrap_or_default()),
            "Write on tides\n\nContinue with the request as written; no further details."
        );
    }
}
