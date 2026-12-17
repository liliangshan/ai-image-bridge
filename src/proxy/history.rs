//! Session-only allowlist. Never accept arbitrary request or response text.
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
    time::{SystemTime, UNIX_EPOCH},
};
const LIMIT: usize = 200;

#[derive(Clone, Copy, serde::Serialize)]
pub struct Entry {
    #[serde(skip)]
    epoch: u64,
    pub timestamp: u64,
    pub port: u16,
    pub protocol: &'static str,
    pub images: Option<usize>,
    pub conversion_us: u64,
    pub input: u64,
    pub output: u64,
    pub status: u16,
}
#[derive(Default)]
struct Buffer {
    epoch: u64,
    rows: VecDeque<Entry>,
}
#[derive(Default, Clone)]
pub struct History(Arc<Mutex<Buffer>>);
impl History {
    pub(super) fn begin(&self, port: u16, path: &str) -> Entry {
        let protocol = match path {
            "/v1/chat/completions" => "Chat Completions",
            "/v1/messages" => "Messages",
            "/v1/responses" => "Responses",
            _ => "Other",
        };
        Entry {
            epoch: self.0.lock().unwrap().epoch,
            timestamp: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis() as u64,
            port,
            protocol,
            images: None,
            conversion_us: 0,
            input: 0,
            output: 0,
            status: 499,
        }
    }
    pub(super) fn push(&self, entry: Entry) {
        let mut buffer = self.0.lock().unwrap();
        if entry.epoch != buffer.epoch {
            return;
        }
        if buffer.rows.len() == LIMIT {
            buffer.rows.pop_back();
        }
        buffer.rows.push_front(entry);
    }
    pub fn list(&self, port: Option<u16>) -> Vec<Entry> {
        self.0
            .lock()
            .unwrap()
            .rows
            .iter()
            .filter(|row| port.is_none_or(|p| p == row.port))
            .copied()
            .collect()
    }
    pub fn clear(&self) {
        let mut b = self.0.lock().unwrap();
        b.epoch = b.epoch.wrapping_add(1);
        b.rows.clear();
    }
}

#[test]
fn eviction_filter_and_clear() {
    let history = History::default();
    for n in 0..=LIMIT {
        history.push(history.begin(n as u16, "/private-marker"));
    }
    let all = history.list(None);
    assert_eq!(all.len(), LIMIT);
    assert_eq!(all[0].port, 200);
    assert!(history.list(Some(0)).is_empty());
    assert_eq!(history.list(Some(12)).len(), 1);
    assert!(!serde_json::to_string(&all)
        .unwrap()
        .contains("private-marker"));
    let pending = history.begin(12, "/v1/messages");
    history.clear();
    history.push(pending);
    assert!(history.list(None).is_empty());
}
