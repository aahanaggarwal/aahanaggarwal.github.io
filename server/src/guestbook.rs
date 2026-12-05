use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const MAX_POSTS_PER_WINDOW: usize = 3;
const RATE_WINDOW: Duration = Duration::from_secs(600);
const MAX_STORED_ENTRIES: usize = 500;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GuestbookEntry {
    pub id: i64,
    pub name: String,
    pub message: String,
    pub created_at: String,
}

#[derive(Default, Serialize, Deserialize)]
struct GuestbookFile {
    next_id: i64,
    entries: Vec<GuestbookEntry>,
}

pub struct GuestbookStore {
    path: PathBuf,
    data: Mutex<GuestbookFile>,
    rate_limits: Mutex<HashMap<String, Vec<Instant>>>,
}

impl GuestbookStore {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let file_data: GuestbookFile = if path.is_file() {
            let raw = fs::read_to_string(path)?;
            serde_json::from_str(&raw).unwrap_or_default()
        } else {
            GuestbookFile {
                next_id: 1,
                entries: Vec::new(),
            }
        };
        Ok(Self {
            path: path.to_path_buf(),
            data: Mutex::new(file_data),
            rate_limits: Mutex::new(HashMap::new()),
        })
    }

    pub fn list(&self, limit: usize) -> Result<Vec<GuestbookEntry>> {
        let guard = self
            .data
            .lock()
            .map_err(|_| anyhow::anyhow!("Store lock poisoned"))?;
        Ok(guard.entries.iter().rev().take(limit).cloned().collect())
    }

    pub fn insert(
        &self,
        client_key: &str,
        raw_name: &str,
        raw_message: &str,
    ) -> Result<GuestbookEntry> {
        let name = clean_text(raw_name, 40);
        let name = if name.is_empty() {
            "anonymous".to_string()
        } else {
            name
        };
        let message = clean_text(raw_message, 280);
        if message.is_empty() {
            bail!("Message cannot be empty.");
        }

        self.check_rate_limit(client_key)?;

        let created_at = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
        let mut guard = self
            .data
            .lock()
            .map_err(|_| anyhow::anyhow!("Store lock poisoned"))?;
        let id = guard.next_id.max(1);
        guard.next_id = id + 1;
        let entry = GuestbookEntry {
            id,
            name,
            message,
            created_at,
        };
        guard.entries.push(entry.clone());
        if guard.entries.len() > MAX_STORED_ENTRIES {
            let excess = guard.entries.len() - MAX_STORED_ENTRIES;
            guard.entries.drain(0..excess);
        }
        persist_atomic(&self.path, &guard)?;
        Ok(entry)
    }

    pub fn delete(&self, id: i64) -> Result<bool> {
        let mut guard = self
            .data
            .lock()
            .map_err(|_| anyhow::anyhow!("Store lock poisoned"))?;
        let before = guard.entries.len();
        guard.entries.retain(|e| e.id != id);
        let removed = guard.entries.len() != before;
        if removed {
            persist_atomic(&self.path, &guard)?;
        }
        Ok(removed)
    }

    fn check_rate_limit(&self, key: &str) -> Result<()> {
        let mut map = self
            .rate_limits
            .lock()
            .map_err(|_| anyhow::anyhow!("Rate limit lock poisoned"))?;
        let now = Instant::now();
        let hits = map.entry(key.to_string()).or_default();
        hits.retain(|t| now.duration_since(*t) < RATE_WINDOW);
        if hits.len() >= MAX_POSTS_PER_WINDOW {
            bail!("Rate limit exceeded. Try again in a few minutes.");
        }
        hits.push(now);
        Ok(())
    }
}

fn persist_atomic(path: &Path, data: &GuestbookFile) -> Result<()> {
    let tmp = path.with_extension("json.tmp");
    let bytes = serde_json::to_vec_pretty(data)?;
    fs::write(&tmp, bytes)?;
    fs::rename(&tmp, path)?;
    Ok(())
}

fn clean_text(raw: &str, max_chars: usize) -> String {
    raw.trim()
        .chars()
        .filter(|c| !c.is_control() || *c == ' ')
        .take(max_chars)
        .collect::<String>()
        .trim()
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inserts_lists_deletes_and_rate_limits() {
        let tmp = std::env::temp_dir().join(format!("aahan-gb-test-{}.json", std::process::id()));
        let _ = fs::remove_file(&tmp);
        let store = GuestbookStore::open(&tmp).unwrap();

        let e1 = store.insert("1.2.3.4", "alice", "hello world").unwrap();
        assert_eq!(e1.name, "alice");
        let e2 = store.insert("1.2.3.4", "  ", "second").unwrap();
        assert_eq!(e2.name, "anonymous");
        store.insert("1.2.3.4", "bob", "third").unwrap();
        assert!(store.insert("1.2.3.4", "bob", "fourth").is_err());

        let items = store.list(10).unwrap();
        assert_eq!(items.len(), 3);
        assert_eq!(items[0].name, "bob");
        assert!(store.delete(e1.id).unwrap());
        assert_eq!(store.list(10).unwrap().len(), 2);

        let _ = fs::remove_file(&tmp);
    }
}
