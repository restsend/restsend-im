use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use super::LinkPreviewResponse;

const TTL: Duration = Duration::from_secs(60 * 60);
const MAX_ENTRIES: usize = 512;

struct Entry {
    value: LinkPreviewResponse,
    inserted: Instant,
}

fn cache() -> &'static Mutex<HashMap<String, Entry>> {
    static CACHE: OnceLock<Mutex<HashMap<String, Entry>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn get(key: &str) -> Option<LinkPreviewResponse> {
    let mut guard = cache().lock().ok()?;
    let entry = guard.get(key)?;
    if entry.inserted.elapsed() > TTL {
        guard.remove(key);
        return None;
    }
    Some(entry.value.clone())
}

pub fn put(key: String, value: LinkPreviewResponse) {
    let Ok(mut guard) = cache().lock() else {
        return;
    };
    let now = Instant::now();
    guard.retain(|_, entry| now.duration_since(entry.inserted) <= TTL);
    if guard.len() >= MAX_ENTRIES && !guard.contains_key(&key) {
        if let Some(oldest) = guard
            .iter()
            .min_by_key(|(_, entry)| entry.inserted)
            .map(|(key, _)| key.clone())
        {
            guard.remove(&oldest);
        }
    }
    guard.insert(
        key,
        Entry {
            value,
            inserted: now,
        },
    );
}

#[cfg(test)]
pub fn clear() {
    if let Ok(mut guard) = cache().lock() {
        guard.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cache_round_trip_and_clear() {
        clear();
        let response = LinkPreviewResponse {
            url: "https://example.com".into(),
            title: "Example".into(),
            ..Default::default()
        };
        put(response.url.clone(), response.clone());
        assert_eq!(get(&response.url), Some(response));
        clear();
        assert!(get("https://example.com").is_none());
    }
}
