//! What the window needs to follow someone else editing a document it has open: the
//! update rows written after a point, and where each agent says it is and what it is doing.
//!
//! Agents write updates under the client id `mcp:<agent name>` ([`agent_client_id`]), so
//! every stored change says who made it. Presence lives in `workspace_presence`, which
//! [`crate::workspace::ensure_schema`] creates; the Tauri app never reads it.

use serde::{Deserialize, Serialize};
use sqlx::{Row, SqlitePool};

use crate::error::AppResult;

/// The prefix of the client id agents write updates under.
pub const AGENT_PREFIX: &str = "mcp:";

/// How long a presence row counts as someone being here, in seconds.
pub const PRESENT_FOR: i64 = 20;

/// The client id an agent called `name` writes under.
pub fn agent_client_id(name: &str) -> String {
    let name = name.trim();
    format!(
        "{AGENT_PREFIX}{}",
        if name.is_empty() { "agent" } else { name }
    )
}

/// The agent's name when `client_id` is an agent's, else None.
pub fn agent_of(client_id: &str) -> Option<&str> {
    client_id
        .strip_prefix(AGENT_PREFIX)
        .or((client_id == "mcp").then_some("agent"))
}

#[derive(Clone, Debug, PartialEq)]
pub struct StoredUpdate {
    pub seq: i64,
    pub update_id: String,
    pub bytes: Vec<u8>,
    pub client_id: String,
}

/// The newest update's position in the log, 0 when there is none, to follow from.
pub async fn latest_seq(pool: &SqlitePool) -> AppResult<i64> {
    Ok(
        sqlx::query_scalar::<_, Option<i64>>("SELECT MAX(rowid) FROM ydoc_updates")
            .fetch_one(pool)
            .await?
            .unwrap_or(0),
    )
}

/// A document's updates stored after `after`, oldest first, at most `limit`.
pub async fn updates_after(
    pool: &SqlitePool,
    document_id: &str,
    after: i64,
    limit: i64,
) -> AppResult<Vec<StoredUpdate>> {
    let rows = sqlx::query(
        "SELECT rowid AS seq, update_id, update_blob, client_id FROM ydoc_updates
         WHERE document_id = ?1 AND rowid > ?2 ORDER BY rowid ASC LIMIT ?3",
    )
    .bind(document_id)
    .bind(after)
    .bind(limit)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .iter()
        .map(|r| StoredUpdate {
            seq: r.get("seq"),
            update_id: r.get("update_id"),
            bytes: r.get("update_blob"),
            client_id: r.get::<Option<String>, _>("client_id").unwrap_or_default(),
        })
        .collect())
}

/// Where an agent is in a document and what it is doing.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Presence {
    pub document_id: String,
    pub agent: String,
    /// What it is doing, in a few words ("Tightening the introduction").
    pub status: String,
    /// A short passage of the document it is at, so the window can put its cursor there.
    pub near: String,
    /// Seconds since it last said so.
    pub age: i64,
}

pub async fn set_presence(
    pool: &SqlitePool,
    document_id: &str,
    agent: &str,
    status: &str,
    near: &str,
) -> AppResult<()> {
    sqlx::query(
        "INSERT INTO workspace_presence (document_id, agent, status, near, updated_at)
         VALUES (?1, ?2, ?3, ?4, strftime('%s','now'))
         ON CONFLICT(document_id, agent) DO UPDATE SET status = excluded.status, near = excluded.near,
           updated_at = excluded.updated_at",
    )
    .bind(document_id)
    .bind(agent.trim())
    .bind(status.trim())
    .bind(near.trim())
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn clear_presence(pool: &SqlitePool, document_id: &str, agent: &str) -> AppResult<()> {
    sqlx::query("DELETE FROM workspace_presence WHERE document_id = ?1 AND agent = ?2")
        .bind(document_id)
        .bind(agent.trim())
        .execute(pool)
        .await?;
    Ok(())
}

/// The agents present in a document now, the most recent first.
pub async fn presence(pool: &SqlitePool, document_id: &str) -> AppResult<Vec<Presence>> {
    let rows = sqlx::query(
        "SELECT document_id, agent, status, near, strftime('%s','now') - updated_at AS age
         FROM workspace_presence WHERE document_id = ?1 AND strftime('%s','now') - updated_at <= ?2
         ORDER BY updated_at DESC",
    )
    .bind(document_id)
    .bind(PRESENT_FOR)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .iter()
        .map(|r| Presence {
            document_id: r.get("document_id"),
            agent: r.get("agent"),
            status: r.get("status"),
            near: r.get("near"),
            age: r.get("age"),
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{db, documents, workspace, ydoc};
    use base64::Engine as _;

    async fn setup() -> (SqlitePool, String) {
        let dir = tempfile::tempdir().expect("temp dir");
        let pool = db::init_pool_at(&dir.path().join("quill.db"))
            .await
            .unwrap();
        std::mem::forget(dir);
        workspace::ensure_schema(&pool).await.unwrap();
        let doc = documents::create(
            &pool,
            documents::NewDocument {
                title: "Essay".into(),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        (pool, doc.id)
    }

    #[tokio::test]
    async fn updates_after_a_point_come_back_in_order_with_their_writer() {
        let (pool, id) = setup().await;
        let start = latest_seq(&pool).await.unwrap();
        let b64 = |b: &[u8]| base64::engine::general_purpose::STANDARD.encode(b);
        ydoc::append_update(&pool, &id, &b64(&[1, 2, 3]), "native-1")
            .await
            .unwrap();
        ydoc::append_update(&pool, &id, &b64(&[4, 5]), &agent_client_id("Claude"))
            .await
            .unwrap();
        let rows = updates_after(&pool, &id, start, 10).await.unwrap();
        assert_eq!(rows.len(), 2);
        assert!(rows[0].seq < rows[1].seq);
        assert_eq!(
            (rows[1].bytes.as_slice(), agent_of(&rows[1].client_id)),
            (&[4u8, 5][..], Some("Claude"))
        );
        assert_eq!(agent_of(&rows[0].client_id), None);
        assert!(updates_after(&pool, &id, rows[1].seq, 10)
            .await
            .unwrap()
            .is_empty());
    }

    #[tokio::test]
    async fn presence_is_set_updated_and_cleared_per_agent() {
        let (pool, id) = setup().await;
        set_presence(&pool, &id, "Claude", "Reading", "")
            .await
            .unwrap();
        set_presence(
            &pool,
            &id,
            "Claude",
            "Tightening the introduction",
            "Morning light",
        )
        .await
        .unwrap();
        let here = presence(&pool, &id).await.unwrap();
        assert_eq!(here.len(), 1);
        assert_eq!(
            (here[0].status.as_str(), here[0].near.as_str()),
            ("Tightening the introduction", "Morning light")
        );
        clear_presence(&pool, &id, "Claude").await.unwrap();
        assert!(presence(&pool, &id).await.unwrap().is_empty());
    }
}
