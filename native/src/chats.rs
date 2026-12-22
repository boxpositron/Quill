//! Conversations per document (`chatSessions.js`): each document keeps a list
//! of sessions, one of them active, each titled by its first question. The web
//! keeps them in WebView storage, so native keeps its own file per document
//! under `chats/`, in the same `{activeId, sessions}` shape.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::assistant::{Message, Role};

const MAX_MESSAGES: usize = 200;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub id: String,
    pub created_at: i64,
    pub updated_at: i64,
    pub title: String,
    pub messages: Vec<Message>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Sessions {
    pub active_id: String,
    pub sessions: Vec<Session>,
}

/// `titleForMessages`: the first question, whitespace collapsed, at most 42 characters.
pub fn title_for(messages: &[Message]) -> String {
    let Some(first) = messages.iter().find(|m| m.role == Role::User && !m.text.trim().is_empty()) else {
        return "New conversation".into();
    };
    let text = first.text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.chars().count() > 42 {
        format!("{}…", text.chars().take(41).collect::<String>().trim_end())
    } else {
        text
    }
}

/// `sessionAge`.
pub fn age(at: i64, now: i64) -> String {
    match (now - at).max(0) {
        d if d < 60_000 => "just now".into(),
        d if d < 3_600_000 => format!("{}m ago", d / 60_000),
        d if d < 86_400_000 => format!("{}h ago", d / 3_600_000),
        d if d < 7 * 86_400_000 => format!("{}d ago", d / 86_400_000),
        _ => {
            use chrono::TimeZone;
            chrono::Local
                .timestamp_millis_opt(at)
                .single()
                .map(|t| t.format("%-m/%-d/%Y").to_string())
                .unwrap_or_default()
        }
    }
}

impl Session {
    /// `newChatSession`.
    pub fn fresh(now: i64) -> Session {
        Session {
            id: format!("chat-{now}-{}", crate::local::salt(now, 6)),
            created_at: now,
            updated_at: now,
            title: "New conversation".into(),
            messages: Vec::new(),
        }
    }
}

impl Sessions {
    pub fn fresh(now: i64) -> Sessions {
        let session = Session::fresh(now);
        Sessions { active_id: session.id.clone(), sessions: vec![session] }
    }

    pub fn active(&self) -> Option<&Session> {
        self.sessions.iter().find(|s| s.id == self.active_id).or(self.sessions.first())
    }

    pub fn active_mut(&mut self) -> &mut Session {
        if self.sessions.is_empty() {
            *self = Sessions::fresh(crate::local::now_ms());
        }
        let at = self.sessions.iter().position(|s| s.id == self.active_id).unwrap_or(0);
        &mut self.sessions[at]
    }

    /// `startNewChat`: a fresh session first, and active.
    pub fn start(&mut self, now: i64) {
        let session = Session::fresh(now);
        self.active_id = session.id.clone();
        self.sessions.insert(0, session);
    }

    /// `switchChatSession`: unknown ids change nothing.
    pub fn switch(&mut self, id: &str) {
        if self.sessions.iter().any(|s| s.id == id) {
            self.active_id = id.to_string();
        }
    }

    /// `deleteChatSession`: the last one going leaves one fresh conversation.
    pub fn delete(&mut self, id: &str, now: i64) {
        self.sessions.retain(|s| s.id != id);
        if self.sessions.is_empty() {
            *self = Sessions::fresh(now);
        } else if self.active_id == id {
            self.active_id = self.sessions[0].id.clone();
        }
    }

    /// Most recently updated first, as the list shows them.
    pub fn ordered(&self) -> Vec<&Session> {
        let mut list: Vec<&Session> = self.sessions.iter().collect();
        list.sort_by_key(|s| std::cmp::Reverse(s.updated_at));
        list
    }
}

/// `loadChatSessions`: a broken or empty record is a fresh conversation, and a reply
/// left unfinished when the app closed is not kept.
pub fn load(dir: &Path, doc: &str, now: i64) -> Sessions {
    let Some(mut saved) = crate::local::read::<Sessions>(dir, "chats", doc).filter(|s| !s.sessions.is_empty()) else {
        return Sessions::fresh(now);
    };
    for session in &mut saved.sessions {
        session.messages.retain(|m| m.role == Role::User || m.error || !m.text.is_empty() || m.card.is_some());
    }
    if !saved.sessions.iter().any(|s| s.id == saved.active_id) {
        saved.active_id = saved.sessions[0].id.clone();
    }
    saved
}

/// `saveChatSessions`: each session's last 200 messages.
pub fn save(app: &crate::app::App, doc: &str, sessions: &Sessions) {
    let mut kept = sessions.clone();
    for session in &mut kept.sessions {
        let extra = session.messages.len().saturating_sub(MAX_MESSAGES);
        session.messages.drain(..extra);
    }
    crate::local::persist(app, "chats", "Conversations", doc.to_string(), kept);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn user(text: &str) -> Message {
        Message::user(text.to_string())
    }

    #[test]
    fn titles_and_ages_read_as_the_web_writes_them() {
        assert_eq!(title_for(&[]), "New conversation");
        assert_eq!(title_for(&[user("  Tighten   the intro ")]), "Tighten the intro");
        let title = title_for(&[user(&"word ".repeat(20))]);
        assert!(title.ends_with('…') && title.chars().count() <= 42, "{title}");
        assert_eq!(age(1_000, 30_000), "just now");
        assert_eq!(age(0, 5 * 60_000), "5m ago");
        assert_eq!(age(0, 3 * 3_600_000), "3h ago");
        assert_eq!(age(0, 2 * 86_400_000), "2d ago");
    }

    #[test]
    fn sessions_start_switch_and_delete_as_chat_sessions_js_does() {
        let mut s = Sessions::fresh(1);
        let first = s.active_id.clone();
        s.start(2);
        assert_eq!(s.sessions.len(), 2);
        assert_ne!(s.active_id, first);
        s.switch("nope");
        assert_ne!(s.active_id, first);
        s.switch(&first);
        assert_eq!(s.active_id, first);
        s.delete(&first, 3);
        assert_eq!(s.sessions.len(), 1);
        assert_ne!(s.active_id, first, "the active one going moves to the next");
        let last = s.active_id.clone();
        s.delete(&last, 4);
        assert_eq!(s.sessions.len(), 1, "deleting the last leaves a fresh one");
        assert_ne!(s.active_id, last);
    }

    #[test]
    fn a_saved_record_reads_back_without_an_unfinished_reply() {
        let dir = tempfile::tempdir().expect("dir");
        let mut s = Sessions::fresh(1);
        let mut unfinished = Message::user(String::new());
        unfinished.role = Role::Assistant;
        s.active_mut().messages = vec![user("Hello"), unfinished];
        crate::local::store(dir.path(), "chats", "d", &s).expect("store");
        let back = load(dir.path(), "d", 5);
        assert_eq!(back.active_id, s.active_id);
        assert_eq!(back.sessions[0].messages.len(), 1, "the empty, unfinished reply is not kept");
        assert_eq!(load(dir.path(), "missing", 5).sessions.len(), 1);
    }
}
