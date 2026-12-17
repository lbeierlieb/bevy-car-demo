//! The web's cache (`Folder::cache`: car models, engine maps) in the browser's IndexedDB
//! (database `car-sim`, store `cache`), not local storage: local storage holds about 5 MB
//! an origin, which the models alone would half fill, and the settings there would stop
//! saving. Each file is kept packed with when it was last used (`[used, bytes]`), at most
//! `kept::CAP` of them (`Kept`).
//!
//! IndexedDB only answers later, so the whole cache is read into memory at the start
//! (`open`, from `main`) and loads are answered from there: one asked for before that
//! read is done (it takes a moment; joining a server takes longer) is missing, and the
//! game asks the server for it as for any file not cached. Writes go to the database
//! behind, in the order made; a failure is logged once (`said`), and the cache then
//! still works in memory for the run.

use std::cell::{Cell, RefCell};

use bevy::prelude::*;
use js_sys::{Array, Promise, Uint8Array};
use wasm_bindgen::{JsCast, JsValue, closure::Closure};
use wasm_bindgen_futures::JsFuture;
use web_sys::{IdbDatabase, IdbFactory, IdbRequest, IdbTransaction, IdbTransactionMode};

use super::kept::{self, Kept};

const DATABASE: &str = "car-sim";
const STORE: &str = "cache";

/// The local storage prefixes the cache once had there: dropped at the start, freeing
/// the space for the settings.
const LOCAL_PREFIXES: [&str; 2] = ["car-sim-model:", "car-sim-maps:"];

enum Write {
    Put(String, Vec<u8>, f64),
    Delete(String),
}

enum Database {
    /// Being opened and read: the writes wait.
    Opening(Vec<Write>),
    Open(IdbDatabase),
    /// None to be had (or it failed): the cache is this run's only.
    Gone,
}

struct Cache {
    kept: Kept,
    database: Database,
}

thread_local! {
    static CACHE: RefCell<Option<Cache>> = const { RefCell::new(None) };
    static SAID: Cell<bool> = const { Cell::new(false) };
    /// Every write transaction's abort handler: made once, as a closure handed to
    /// JavaScript per transaction would never be freed (most never abort).
    static ABORTED: Closure<dyn FnMut(JsValue)> = Closure::new(|event: JsValue| {
        let err = js_sys::Reflect::get(&event, &"target".into())
            .ok()
            .and_then(|target| target.dyn_into::<IdbTransaction>().ok())
            .and_then(|transaction| transaction.error())
            .map_or(JsValue::NULL, JsValue::from);
        said("couldn't be written", &err);
    });
}

/// Logs the cache's first failure (only).
fn said(what: &str, err: &JsValue) {
    if !SAID.replace(true) {
        warn!("The browser's cache (IndexedDB) {what}: {err:?}; kept for this run only");
    }
}

/// Runs `f` on the cache, opening it first if it isn't.
fn with<T>(f: impl FnOnce(&mut Cache) -> T) -> T {
    CACHE.with_borrow_mut(|cache| {
        let cache = cache.get_or_insert_with(|| {
            wasm_bindgen_futures::spawn_local(read());
            Cache {
                kept: Kept::new(kept::CAP),
                database: Database::Opening(Vec::new()),
            }
        });
        f(cache)
    })
}

/// Opens the cache and reads it into memory (at the start, so it's there when needed).
pub fn open() {
    with(|_| ());
    drop_local();
}

fn drop_local() {
    let Some(storage) = web_sys::window().and_then(|w| w.local_storage().ok().flatten()) else {
        return;
    };
    let count = storage.length().unwrap_or(0);
    let old: Vec<String> = (0..count)
        .filter_map(|i| storage.key(i).ok().flatten())
        .filter(|key| LOCAL_PREFIXES.iter().any(|p| key.starts_with(p)))
        .collect();
    for key in old {
        let _ = storage.remove_item(&key);
    }
}

pub fn load(key: &str) -> Option<String> {
    let now = js_sys::Date::now();
    let (text, rewrite) = with(|cache| {
        let (bytes, first) = cache.kept.get(key, now)?;
        let text = kept::unpack(bytes);
        let rewrite = first.then(|| Write::Put(key.to_string(), bytes.to_vec(), now));
        Some((text, rewrite))
    })?;
    // Its first use this run written down (for which files go first).
    write(rewrite.into_iter().collect());
    text
}

pub fn save(key: &str, text: &str) {
    let now = js_sys::Date::now();
    let bytes = kept::pack(text);
    let dropped = with(|cache| cache.kept.put(key, bytes.clone(), now));
    let mut writes = Vec::new();
    if !dropped.iter().any(|d| d == key) {
        writes.push(Write::Put(key.to_string(), bytes, now));
    }
    writes.extend(dropped.into_iter().map(Write::Delete));
    write(writes);
}

pub fn delete(key: &str) {
    with(|cache| cache.kept.remove(key));
    write(vec![Write::Delete(key.to_string())]);
}

/// Writes to the database (or, while it opens, keeps them for when it is).
fn write(mut writes: Vec<Write>) {
    if writes.is_empty() {
        return;
    }
    let database = with(|cache| match &mut cache.database {
        Database::Opening(waiting) => {
            waiting.append(&mut writes);
            None
        }
        Database::Open(database) => Some(database.clone()),
        Database::Gone => None,
    });
    if let Some(database) = database
        && let Err(err) = write_now(&database, writes)
    {
        said("couldn't be written", &err);
    }
}

/// The writes in one transaction; one failing later (over the quota) aborts it, logged
/// by its handler.
fn write_now(database: &IdbDatabase, writes: Vec<Write>) -> Result<(), JsValue> {
    let transaction =
        database.transaction_with_str_and_mode(STORE, IdbTransactionMode::Readwrite)?;
    ABORTED.with(|aborted| transaction.set_onabort(Some(aborted.as_ref().unchecked_ref())));
    let store = transaction.object_store(STORE)?;
    for write in writes {
        match write {
            Write::Put(key, bytes, used) => {
                let record = Array::of2(&JsValue::from_f64(used), &Uint8Array::from(&bytes[..]));
                store.put_with_key(&record, &JsValue::from(key))?;
            }
            Write::Delete(key) => {
                store.delete(&JsValue::from(key))?;
            }
        }
    }
    Ok(())
}

/// A request's result, when it's done: the handlers are set at once (so a request that
/// finishes before another awaited one isn't missed).
fn done(request: &IdbRequest) -> impl Future<Output = Result<JsValue, JsValue>> + use<> {
    let promise = Promise::new(&mut |resolve, reject| {
        request.set_onsuccess(Some(&resolve));
        request.set_onerror(Some(&reject));
    });
    let request = request.clone();
    async move {
        JsFuture::from(promise).await?;
        request.result()
    }
}

/// Opens the database, reads every file into memory and writes what waited.
async fn read() {
    let (database, records) = match open_and_read().await {
        Ok(found) => found,
        Err(err) => {
            said("couldn't be opened", &err);
            with(|cache| cache.database = Database::Gone);
            return;
        }
    };
    let (dropped, waiting) = with(|cache| {
        let mut dropped = Vec::new();
        for (key, record) in records {
            let record = Array::from(&record);
            let used = record.get(0).as_f64();
            let bytes = record.get(1).dyn_into::<Uint8Array>().ok();
            match (key.as_string(), used, bytes) {
                (Some(key), Some(used), Some(bytes)) => {
                    dropped.extend(cache.kept.found(key, bytes.to_vec(), used));
                }
                // Not a file of ours: dropped.
                (key, ..) => dropped.extend(key),
            }
        }
        let waiting = match std::mem::replace(&mut cache.database, Database::Open(database)) {
            Database::Opening(waiting) => waiting,
            _ => Vec::new(),
        };
        (dropped, waiting)
    });
    let mut writes: Vec<Write> = dropped.into_iter().map(Write::Delete).collect();
    writes.extend(waiting);
    write(writes);
}

async fn open_and_read() -> Result<(IdbDatabase, Vec<(JsValue, JsValue)>), JsValue> {
    let factory =
        js_sys::Reflect::get(&js_sys::global(), &"indexedDB".into())?.dyn_into::<IdbFactory>()?;
    let opening = factory.open_with_u32(DATABASE, 1)?;
    let request = opening.clone();
    let upgrade = Closure::once_into_js(move |_: JsValue| {
        if let Ok(database) = request.result() {
            let database: IdbDatabase = database.unchecked_into();
            if let Err(err) = database.create_object_store(STORE) {
                said("couldn't be made", &err);
            }
        }
    });
    opening.set_onupgradeneeded(Some(upgrade.unchecked_ref()));
    let database: IdbDatabase = done(&opening).await?.unchecked_into();
    let store = (database.transaction_with_str(STORE)?).object_store(STORE)?;
    let keys = done(&store.get_all_keys()?);
    let values = done(&store.get_all()?);
    let (keys, values) = (Array::from(&keys.await?), Array::from(&values.await?));
    Ok((database, keys.iter().zip(values.iter()).collect()))
}

/// The cache in a browser: run by hand (see "Web storage" in `src/net/CLAUDE.md`); under
/// node, with no IndexedDB, it passes at once.
#[cfg(test)]
mod tests {
    use super::*;
    use wasm_bindgen_test::wasm_bindgen_test;

    async fn pause(ms: u32) {
        let promise = Promise::new(&mut |resolve, _| {
            let global = js_sys::global();
            let set = js_sys::Reflect::get(&global, &"setTimeout".into()).unwrap();
            let set: js_sys::Function = set.unchecked_into();
            set.call2(&JsValue::NULL, &resolve, &ms.into()).unwrap();
        });
        JsFuture::from(promise).await.unwrap();
    }

    /// As at the next start: the cache read in again.
    async fn restart() {
        CACHE.with_borrow_mut(|cache| *cache = None);
        open();
        pause(500).await;
    }

    #[wasm_bindgen_test]
    async fn files_kept_across_starts_beside_the_settings() {
        let global = js_sys::global();
        let factory = js_sys::Reflect::get(&global, &"indexedDB".into()).unwrap();
        if factory.is_undefined() {
            return;
        }
        let local = web_sys::window().unwrap().local_storage().unwrap().unwrap();
        local.set_item("car-sim-maps:old", "dropped").unwrap();
        let long = "v 1 2 3\n".repeat(10_000);
        // Saved while the database still opens, and after.
        save("test:a", "one");
        save("test:b", &long);
        pause(500).await;
        save("test:c", "three");
        delete("test:a");
        restart().await;
        assert_eq!(load("test:a"), None);
        assert_eq!(load("test:b").as_deref(), Some(long.as_str()));
        assert_eq!(load("test:c").as_deref(), Some("three"));
        assert_eq!(local.get_item("car-sim-maps:old").unwrap(), None);
        // The settings save beside it.
        local.set_item("car-sim-settings:test", "kept").unwrap();
        assert_eq!(
            local.get_item("car-sim-settings:test").unwrap().as_deref(),
            Some("kept")
        );
        local.remove_item("car-sim-settings:test").unwrap();
        assert!(!SAID.get(), "a write failed");
        delete("test:b");
        delete("test:c");
        pause(200).await;
    }
}
