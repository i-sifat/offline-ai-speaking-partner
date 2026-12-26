//! Local persistence: sessions, turns, and scores.
//!
//! SQLite (rusqlite, bundled) is the shipped implementation for both
//! platforms. An in-memory implementation backs tests. Raw audio is not
//! stored by default; only transcripts and scores are persisted.

use rusqlite::{params, Connection};
use std::path::Path;
use std::sync::Mutex;

#[derive(Debug, Clone, PartialEq)]
pub struct TurnRecord {
    pub session_id: String,
    pub user_text: String,
    pub assistant_text: String,
    pub sentence_acceptance: Option<f32>,
    /// Unix seconds.
    pub created_at: i64,
}

pub trait SessionStore: Send {
    fn save_turn(&self, turn: &TurnRecord) -> Result<(), String>;
    fn turns_for_session(&self, session_id: &str) -> Result<Vec<TurnRecord>, String>;
    fn turn_count(&self, session_id: &str) -> Result<usize, String>;
}

/// In-memory store for tests and short-lived hosts.
#[derive(Debug, Default)]
pub struct InMemoryStore {
    turns: Mutex<Vec<TurnRecord>>,
}

impl InMemoryStore {
    pub fn new() -> Self {
        Self::default()
    }
}

impl SessionStore for InMemoryStore {
    fn save_turn(&self, turn: &TurnRecord) -> Result<(), String> {
        self.turns
            .lock()
            .map_err(|_| "store lock poisoned".to_string())?
            .push(turn.clone());
        Ok(())
    }

    fn turns_for_session(&self, session_id: &str) -> Result<Vec<TurnRecord>, String> {
        let turns = self
            .turns
            .lock()
            .map_err(|_| "store lock poisoned".to_string())?;
        Ok(turns
            .iter()
            .filter(|t| t.session_id == session_id)
            .cloned()
            .collect())
    }

    fn turn_count(&self, session_id: &str) -> Result<usize, String> {
        Ok(self.turns_for_session(session_id)?.len())
    }
}

/// SQLite-backed store. `path` may be `":memory:"` for tests.
pub struct SqliteStore {
    connection: Mutex<Connection>,
}

impl SqliteStore {
    pub fn open(path: &Path) -> Result<Self, String> {
        let connection = Connection::open(path).map_err(|e| format!("open sqlite: {e}"))?;
        connection
            .execute_batch(
                "CREATE TABLE IF NOT EXISTS turns (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    session_id TEXT NOT NULL,
                    user_text TEXT NOT NULL,
                    assistant_text TEXT NOT NULL,
                    sentence_acceptance REAL,
                    created_at INTEGER NOT NULL
                );",
            )
            .map_err(|e| format!("create schema: {e}"))?;
        Ok(Self {
            connection: Mutex::new(connection),
        })
    }
}

impl SessionStore for SqliteStore {
    fn save_turn(&self, turn: &TurnRecord) -> Result<(), String> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| "store lock poisoned".to_string())?;
        connection
            .execute(
                "INSERT INTO turns (session_id, user_text, assistant_text, sentence_acceptance, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    turn.session_id,
                    turn.user_text,
                    turn.assistant_text,
                    turn.sentence_acceptance,
                    turn.created_at
                ],
            )
            .map_err(|e| format!("insert turn: {e}"))?;
        Ok(())
    }

    fn turns_for_session(&self, session_id: &str) -> Result<Vec<TurnRecord>, String> {
        let connection = self
            .connection
            .lock()
            .map_err(|_| "store lock poisoned".to_string())?;
        let mut statement = connection
            .prepare(
                "SELECT session_id, user_text, assistant_text, sentence_acceptance, created_at
                 FROM turns WHERE session_id = ?1 ORDER BY id",
            )
            .map_err(|e| format!("prepare: {e}"))?;
        let rows = statement
            .query_map(params![session_id], |row| {
                Ok(TurnRecord {
                    session_id: row.get(0)?,
                    user_text: row.get(1)?,
                    assistant_text: row.get(2)?,
                    sentence_acceptance: row.get(3)?,
                    created_at: row.get(4)?,
                })
            })
            .map_err(|e| format!("query: {e}"))?;
        let mut turns = Vec::new();
        for row in rows {
            turns.push(row.map_err(|e| format!("read turn: {e}"))?);
        }
        Ok(turns)
    }

    fn turn_count(&self, session_id: &str) -> Result<usize, String> {
        Ok(self.turns_for_session(session_id)?.len())
    }
}

pub fn now_unix_seconds() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_turn(session: &str, user: &str) -> TurnRecord {
        TurnRecord {
            session_id: session.to_string(),
            user_text: user.to_string(),
            assistant_text: "reply".to_string(),
            sentence_acceptance: Some(0.8),
            created_at: 1_700_000_000,
        }
    }

    #[test]
    fn in_memory_store_round_trips_turns() {
        let store = InMemoryStore::new();
        store.save_turn(&sample_turn("s1", "hello")).expect("save");
        store.save_turn(&sample_turn("s2", "other")).expect("save");
        store.save_turn(&sample_turn("s1", "again")).expect("save");
        assert_eq!(store.turn_count("s1").expect("count"), 2);
        let turns = store.turns_for_session("s1").expect("load");
        assert_eq!(turns[0].user_text, "hello");
        assert_eq!(turns[1].user_text, "again");
    }

    #[test]
    fn sqlite_store_round_trips_turns() {
        let store = SqliteStore::open(Path::new(":memory:")).expect("open");
        store.save_turn(&sample_turn("s1", "hello")).expect("save");
        store.save_turn(&sample_turn("s1", "world")).expect("save");
        let turns = store.turns_for_session("s1").expect("load");
        assert_eq!(turns.len(), 2);
        assert_eq!(turns[1].user_text, "world");
        assert_eq!(turns[0].sentence_acceptance, Some(0.8_f32));
    }
}
