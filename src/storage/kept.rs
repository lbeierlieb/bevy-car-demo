//! What the web's cache holds (`super::web`), in memory: each file packed, with when it
//! was last used, the whole kept under a size (`CAP`) by dropping the files used longest
//! ago. Plain bookkeeping, so the native tests check it.

use std::collections::HashMap;

/// The most the cache keeps, packed (in memory too, as the web reads it whole at the
/// start): all the models and every factory engine's maps take under a quarter of it.
pub const CAP: usize = 12 << 20;

/// A file packed (zlib, as the server sends models and maps).
pub fn pack(text: &str) -> Vec<u8> {
    miniz_oxide::deflate::compress_to_vec_zlib(text.as_bytes(), 6)
}

/// A file's text from `pack`'s bytes.
pub fn unpack(bytes: &[u8]) -> Option<String> {
    let text = miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(bytes, 32 << 20).ok()?;
    String::from_utf8(text).ok()
}

pub struct Kept {
    files: HashMap<String, File>,
    /// The packed bytes of all `files`.
    total: usize,
    cap: usize,
}

struct File {
    bytes: Vec<u8>,
    /// When it was last used (ms, the browser's clock).
    used: f64,
    /// Used this run (so `used` has been written down).
    touched: bool,
}

impl Kept {
    pub fn new(cap: usize) -> Self {
        Self {
            files: HashMap::new(),
            total: 0,
            cap,
        }
    }

    /// The bytes kept under `key`, now used; with whether that's the first use this run
    /// (the time to be written down with the file, for `evict`).
    pub fn get(&mut self, key: &str, now: f64) -> Option<(&[u8], bool)> {
        let file = self.files.get_mut(key)?;
        file.used = now;
        let first = !std::mem::replace(&mut file.touched, true);
        Some((&file.bytes, first))
    }

    /// Keeps `bytes` under `key`: the keys dropped for it (`key` itself if it's too big
    /// to keep), to be deleted from the database.
    pub fn put(&mut self, key: &str, bytes: Vec<u8>, now: f64) -> Vec<String> {
        self.remove(key);
        if bytes.len() > self.cap {
            return vec![key.to_string()];
        }
        self.total += bytes.len();
        let file = File {
            bytes,
            used: now,
            touched: true,
        };
        self.files.insert(key.to_string(), file);
        self.evict(Some(key))
    }

    /// A file found in the database at the start, last used at `used`: kept unless one was
    /// put under its key meanwhile (newer). The keys dropped, to be deleted.
    pub fn found(&mut self, key: String, bytes: Vec<u8>, used: f64) -> Vec<String> {
        if self.files.contains_key(&key) {
            return Vec::new();
        }
        self.total += bytes.len();
        let file = File {
            bytes,
            used,
            touched: false,
        };
        self.files.insert(key, file);
        self.evict(None)
    }

    pub fn remove(&mut self, key: &str) {
        if let Some(file) = self.files.remove(key) {
            self.total -= file.bytes.len();
        }
    }

    /// Drops the files used longest ago (never `keep`) till the rest fit under the cap.
    fn evict(&mut self, keep: Option<&str>) -> Vec<String> {
        let mut dropped = Vec::new();
        while self.total > self.cap {
            let oldest = (self.files.iter())
                .filter(|(key, _)| Some(key.as_str()) != keep)
                .min_by(|a, b| a.1.used.total_cmp(&b.1.used))
                .map(|(key, _)| key.clone());
            let Some(oldest) = oldest else { break };
            self.remove(&oldest);
            dropped.push(oldest);
        }
        dropped
    }

    #[cfg(test)]
    fn total(&self) -> usize {
        self.total
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packs_and_unpacks() {
        let text = "carmodel 1\npiece Shell\nv 1 2 3\n".repeat(100);
        let packed = pack(&text);
        assert!(packed.len() < text.len() / 10);
        assert_eq!(unpack(&packed).as_deref(), Some(text.as_str()));
        assert_eq!(unpack(b"not packed"), None);
    }

    /// Every built-in model and factory engine's maps, packed, take at most a quarter
    /// of the cap (as `CAP` says), so dyno builds and a new catalogue's models fit beside.
    #[test]
    fn the_cap_holds_all_models_and_stock_maps_four_times() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut total = 0;
        for dir in ["src/catalogue/models", "src/physics/engine/baked"] {
            for entry in std::fs::read_dir(root.join(dir)).unwrap() {
                let text = std::fs::read_to_string(entry.unwrap().path()).unwrap();
                total += pack(&text).len();
            }
        }
        assert!(total > 0 && total * 4 < CAP, "{total} bytes packed");
    }

    #[test]
    fn keeps_under_the_cap_dropping_the_least_recently_used() {
        let mut kept = Kept::new(100);
        assert!(kept.put("a", vec![0; 40], 1.0).is_empty());
        assert!(kept.put("b", vec![1; 40], 2.0).is_empty());
        // "a" used after "b": "b" goes first.
        assert_eq!(kept.get("a", 3.0), Some((&[0; 40][..], false)));
        assert_eq!(kept.put("c", vec![2; 40], 4.0), ["b"]);
        assert!(kept.get("b", 5.0).is_none());
        assert_eq!(kept.total(), 80);
        // Put again under the same key: replaced, not counted twice.
        assert!(kept.put("c", vec![3; 50], 6.0).is_empty());
        assert_eq!(kept.total(), 90);
        // Never the one being put, even if it's the oldest by the clock.
        assert_eq!(kept.put("d", vec![4; 60], 0.0), ["a", "c"]);
        assert_eq!(kept.total(), 60);
        // Too big to keep at all: dropped itself (and from the database).
        assert_eq!(kept.put("d", vec![5; 101], 7.0), ["d"]);
        assert_eq!(kept.total(), 0);
        kept.remove("nothing");
        assert_eq!(kept.total(), 0);
    }

    #[test]
    fn found_files_count_and_yield_to_newer() {
        let mut kept = Kept::new(100);
        assert!(kept.put("a", vec![0; 30], 10.0).is_empty());
        // The database's older "a" doesn't replace the one put meanwhile.
        assert!(kept.found("a".into(), vec![9; 50], 1.0).is_empty());
        assert_eq!(kept.get("a", 11.0), Some((&[0; 30][..], false)));
        // First use this run of a found file: its time is to be written down, once.
        assert!(kept.found("b".into(), vec![1; 30], 2.0).is_empty());
        assert_eq!(kept.get("b", 12.0).map(|(_, first)| first), Some(true));
        assert_eq!(kept.get("b", 13.0).map(|(_, first)| first), Some(false));
        // More found than fits: the least recently used go.
        assert!(kept.found("c".into(), vec![2; 30], 3.0).is_empty());
        assert_eq!(kept.found("d".into(), vec![3; 30], 4.0), ["c"]);
        assert_eq!(kept.total(), 90);
    }
}
