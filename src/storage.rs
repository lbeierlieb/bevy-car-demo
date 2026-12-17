//! Text files kept between runs, by name: in a folder under the config or cache directory
//! (`~/.config/car-sim/…`, `~/.cache/car-sim/…`; on Windows `%APPDATA%\car-sim\…` and
//! `%LOCALAPPDATA%\car-sim\…`); on the web the settings in the browser's local storage, the
//! cache in its IndexedDB (`web`: local storage is too small for it).

#[cfg(any(test, target_arch = "wasm32"))]
mod kept;
#[cfg(target_arch = "wasm32")]
mod web;

/// Opens the web's cache and reads it in (at the start, so it's there when needed; see
/// `web`).
#[cfg(target_arch = "wasm32")]
pub use web::open as open_cache;

/// A folder of text files with one extension, or on the web the keys with one prefix.
pub struct Folder {
    /// Kept in the cache directory (can be deleted), rather than with the settings; on
    /// the web in IndexedDB, at most `kept::CAP` of it, the least recently used dropped.
    pub cache: bool,
    pub name: &'static str,
    pub extension: &'static str,
    pub web_prefix: &'static str,
}

/// What a folder of the game's holds, which decides where it is.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Copy)]
pub enum Kind {
    /// Settings (`~/.config`).
    Config,
    /// What can be worked out again: engine maps (`~/.cache`).
    Cache,
}

/// The game's folder of a kind: `car-sim` under the XDG directory (or its default under
/// `HOME`); on Windows under `%APPDATA%` (config) or `%LOCALAPPDATA%` (cache).
#[cfg(not(target_arch = "wasm32"))]
pub fn game_dir(kind: Kind) -> Option<std::path::PathBuf> {
    use std::path::{Path, PathBuf};
    let (variable, fallback) = match kind {
        Kind::Config => ("XDG_CONFIG_HOME", ".config"),
        Kind::Cache => ("XDG_CACHE_HOME", ".cache"),
    };
    let xdg = || {
        std::env::var_os(variable)
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|home| Path::new(&home).join(fallback)))
    };
    let base = if cfg!(windows) {
        let windows = match kind {
            Kind::Cache => "LOCALAPPDATA",
            Kind::Config => "APPDATA",
        };
        std::env::var_os(windows).map(PathBuf::from).or_else(xdg)
    } else {
        xdg()
    }?;
    Some(base.join("car-sim"))
}

#[cfg(not(target_arch = "wasm32"))]
impl Folder {
    /// Tests keep away from the game's own folders: theirs are this run's, under the
    /// system's temporary folder.
    #[cfg(test)]
    fn dir(&self) -> Option<std::path::PathBuf> {
        let run = format!("car-sim-test-{}", std::process::id());
        Some(std::env::temp_dir().join(run).join(self.name))
    }

    #[cfg(not(test))]
    fn dir(&self) -> Option<std::path::PathBuf> {
        let kind = if self.cache {
            Kind::Cache
        } else {
            Kind::Config
        };
        Some(game_dir(kind)?.join(self.name))
    }

    pub fn load(&self, name: &str) -> Option<String> {
        load_in(&self.dir()?, name, self.extension)
    }

    pub fn save(&self, name: &str, text: &str) -> Result<(), String> {
        let dir = self.dir().ok_or("no home directory")?;
        save_in(&dir, name, self.extension, text)
    }

    pub fn delete(&self, name: &str) {
        if let Some(dir) = self.dir() {
            delete_in(&dir, name, self.extension);
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod files {
    use std::path::Path;

    pub fn load_in(dir: &Path, name: &str, extension: &str) -> Option<String> {
        std::fs::read_to_string(dir.join(name).with_extension(extension)).ok()
    }

    pub fn save_in(dir: &Path, name: &str, extension: &str, text: &str) -> Result<(), String> {
        let path = dir.join(name).with_extension(extension);
        std::fs::create_dir_all(dir)
            .and_then(|()| std::fs::write(&path, text))
            .map_err(|err| format!("{}: {err}", path.display()))
    }

    pub fn delete_in(dir: &Path, name: &str, extension: &str) {
        let _ = std::fs::remove_file(dir.join(name).with_extension(extension));
    }
}

#[cfg(not(target_arch = "wasm32"))]
use files::*;

#[cfg(target_arch = "wasm32")]
impl Folder {
    fn storage() -> Option<web_sys::Storage> {
        web_sys::window()?.local_storage().ok()?
    }

    pub fn load(&self, name: &str) -> Option<String> {
        let key = format!("{}{name}", self.web_prefix);
        if self.cache {
            return web::load(&key);
        }
        Self::storage()?.get_item(&key).ok()?
    }

    /// The cache's writes finish later: a failure is logged there.
    pub fn save(&self, name: &str, text: &str) -> Result<(), String> {
        let key = format!("{}{name}", self.web_prefix);
        if self.cache {
            web::save(&key, text);
            return Ok(());
        }
        let storage = Self::storage().ok_or("no local storage")?;
        (storage.set_item(&key, text)).map_err(|err| format!("the browser refused it: {err:?}"))
    }

    pub fn delete(&self, name: &str) {
        let key = format!("{}{name}", self.web_prefix);
        if self.cache {
            web::delete(&key);
        } else if let Some(storage) = Self::storage() {
            let _ = storage.remove_item(&key);
        }
    }
}

/// The files themselves (natively).
#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    #[test]
    fn saves_loads_and_deletes() {
        let dir = std::env::temp_dir().join(format!("car-sim-storage-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(load_in(&dir, "a tune", "tune"), None);
        save_in(&dir, "b tune", "tune", "two").unwrap();
        save_in(&dir, "a tune", "tune", "one").unwrap();
        assert_eq!(load_in(&dir, "a tune", "tune").as_deref(), Some("one"));
        assert_eq!(load_in(&dir, "b tune", "tune").as_deref(), Some("two"));
        delete_in(&dir, "a tune", "tune");
        assert_eq!(load_in(&dir, "a tune", "tune"), None);
        assert_eq!(load_in(&dir, "b tune", "tune").as_deref(), Some("two"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
