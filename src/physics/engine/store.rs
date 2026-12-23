//! Where engine maps come from without baking: the maps of the built-in catalogue's
//! factory engines come baked with the game (`baked/`), found by their fingerprint; not on
//! the web, which only plays on a server and gets them from it. After
//! changing the cycle simulation, the maps' code or a factory engine, bake them again with
//! `cargo test --profile release-dev bake_stock_maps -- --ignored` (a test checks they're
//! current).

use super::hardware::EngineHardware;
use super::maps::{EngineMaps, fingerprint};

/// The maps baked with the game, by the factory code of their engine; and two engines
/// the tests measure against (`REFERENCES`).
#[cfg(any(test, not(target_arch = "wasm32")))]
const BAKED: [(&str, &str); 19] = [
    ("B16", include_str!("baked/b16.maps")),
    ("B20", include_str!("baked/b20.maps")),
    ("B16R", include_str!("baked/b16r.maps")),
    ("R80", include_str!("baked/r80.maps")),
    ("K20", include_str!("baked/k20.maps")),
    ("K20R", include_str!("baked/k20r.maps")),
    ("K24", include_str!("baked/k24.maps")),
    ("K20S", include_str!("baked/k20s.maps")),
    ("D23T", include_str!("baked/d23t.maps")),
    ("H50", include_str!("baked/h50.maps")),
    ("F47", include_str!("baked/f47.maps")),
    ("N16", include_str!("baked/n16.maps")),
    ("T15", include_str!("baked/t15.maps")),
    ("T16T", include_str!("baked/t16t.maps")),
    ("S36", include_str!("baked/s36.maps")),
    ("S40", include_str!("baked/s40.maps")),
    ("S37T", include_str!("baked/s37t.maps")),
    ("W20", include_str!("baked/w20.maps")),
    ("B16T", include_str!("baked/b16t.maps")),
];

/// None on the web, which has no maps baked with it.
#[cfg(all(not(test), target_arch = "wasm32"))]
fn stock_text(_: u64) -> Option<&'static str> {
    None
}

/// The text of the maps baked with the game for the hardware with `fingerprint`, if it's
/// a factory engine's: found by the fingerprint in the text's first lines.
#[cfg(any(test, not(target_arch = "wasm32")))]
fn stock_text(fingerprint: u64) -> Option<&'static str> {
    let tag = format!("fingerprint {fingerprint:016x}");
    (BAKED.iter())
        .find(|(_, text)| text.lines().take(3).any(|line| line == tag))
        .map(|(_, text)| *text)
}

/// Whether the maps for `hardware` come baked with the game.
pub fn is_stock(hardware: &EngineHardware) -> bool {
    stock_text(fingerprint(hardware)).is_some()
}

/// The maps baked with the game for the hardware with `fingerprint`, as compressed text
/// for the network (see `unpack`): packed once (`pack_ahead`), not at each ask.
pub fn packed(fingerprint: u64) -> Option<Vec<u8>> {
    #[cfg(any(test, server))]
    return PACKED.get(&fingerprint).cloned();
    #[cfg(not(any(test, server)))]
    stock_text(fingerprint).map(pack)
}

/// The maps baked with the game, packed, by the fingerprint in their text.
#[cfg(any(test, server))]
static PACKED: std::sync::LazyLock<std::collections::HashMap<u64, Vec<u8>>> =
    std::sync::LazyLock::new(|| {
        (BAKED.iter())
            .filter_map(|(_, text)| {
                let print = (text.lines().take(3)).find_map(|l| l.strip_prefix("fingerprint "))?;
                Some((u64::from_str_radix(print, 16).ok()?, pack(text)))
            })
            .collect()
    });

/// Packs the maps baked with the game now, on a thread of its own (a server starting:
/// its thread never packs them).
#[cfg(server)]
pub fn pack_ahead() {
    std::thread::spawn(|| std::sync::LazyLock::force(&PACKED));
}

/// Maps' text (`EngineMaps::to_text`) compressed for the network (see `unpack`).
pub fn pack(text: &str) -> Vec<u8> {
    miniz_oxide::deflate::compress_to_vec_zlib(text.as_bytes(), 6)
}

/// Maps' text from `packed`.
pub fn unpack(bytes: &[u8]) -> Option<String> {
    let text = miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(bytes, 16 << 20).ok()?;
    String::from_utf8(text).ok()
}

impl EngineMaps {
    /// The maps for `hardware`: baked with the game for the stock builds, or baked now
    /// (only the server's baking threads may; not on the web, which never bakes).
    #[cfg(any(test, server))]
    pub fn for_hardware(hardware: &EngineHardware) -> Self {
        Self::stock(hardware).unwrap_or_else(|| Self::bake_once(hardware))
    }

    #[cfg(all(not(test), server))]
    fn bake_once(hardware: &EngineHardware) -> Self {
        Self::bake(hardware)
    }

    /// In the tests, each build is baked once for all of them: several tests (and cars
    /// in one test) ask for the same changed engine, and a bake takes seconds on every
    /// core. The bake is deterministic, so they get what they'd have baked.
    #[cfg(test)]
    fn bake_once(hardware: &EngineHardware) -> Self {
        use std::collections::HashMap;
        use std::sync::{Arc, LazyLock, Mutex, OnceLock};
        type Baked = Arc<OnceLock<EngineMaps>>;
        static CACHE: LazyLock<Mutex<HashMap<u64, Baked>>> = LazyLock::new(Default::default);
        let slot = (CACHE.lock().unwrap())
            .entry(fingerprint(hardware))
            .or_default()
            .clone();
        // Outside the lock: another test asking for the same build waits for this bake,
        // others go on.
        slot.get_or_init(|| Self::bake(hardware)).clone()
    }

    /// The maps baked with the game, if `hardware` is (on the cylinder side) a factory
    /// engine.
    pub fn stock(hardware: &EngineHardware) -> Option<Self> {
        let fingerprint = fingerprint(hardware);
        Self::from_text(stock_text(fingerprint)?, fingerprint)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalogue::builtin;
    use crate::physics::engine::parts::Parts;

    /// The built-in catalogue's factory engines: the hardware, the file its maps are in,
    /// and the maps' text.
    fn stock() -> Vec<(EngineHardware, String, &'static str)> {
        let catalogue = builtin();
        let mut stock = Vec::new();
        for (f, family) in catalogue.families.iter().enumerate() {
            for (v, version) in family.versions.iter().enumerate() {
                let hardware = Parts::of_version(&catalogue, f, v).hardware();
                let file = format!("{}.maps", version.code.to_lowercase());
                let text = (BAKED.iter())
                    .find(|(code, _)| *code == version.code)
                    .map_or("", |(_, text)| *text);
                stock.push((hardware, file, text));
            }
        }
        // The engines tests measure against: the 2-litre four everything is scaled from,
        // and the 1.6 turbocharged.
        let references = [
            ("W20", EngineHardware::default()),
            ("B16T", EngineHardware::turbo()),
        ];
        for (code, hardware) in references {
            let file = format!("{}.maps", code.to_lowercase());
            let text = (BAKED.iter())
                .find(|(baked, _)| *baked == code)
                .map_or("", |(_, text)| *text);
            stock.push((hardware, file, text));
        }
        stock
    }

    #[test]
    #[ignore = "bakes the stock maps into src/physics/engine/baked"]
    fn bake_stock_maps() {
        for (hardware, file, _) in stock() {
            let path = format!(
                "{}/src/physics/engine/baked/{file}",
                env!("CARGO_MANIFEST_DIR")
            );
            let text = EngineMaps::bake(&hardware).to_text(&hardware);
            std::fs::write(&path, text).unwrap();
        }
    }

    /// The factory's headers have primaries as big as a cylinder's ports, to the last digit or the one
    /// before: the maps were made so. (Says what the files' `bore` has to be where one isn't.)
    #[test]
    fn factory_primaries_are_as_wide_as_the_ports() {
        use crate::physics::engine::ports::{exhaust_area, exhaust_bore, pipe_area};
        let wrong: Vec<String> = (stock().iter())
            .filter_map(|(hardware, file, _)| {
                let area = exhaust_area(hardware);
                let off = pipe_area(hardware.exhaust.manifold.primary_bore) / area - 1.0;
                (off.abs() > 4e-16)
                    .then(|| format!("{file}: bore: {:?} ({off:e})", exhaust_bore(hardware)))
            })
            .collect();
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    #[test]
    fn the_server_sends_the_stock_maps_packed() {
        let hardware = Parts::stock().hardware();
        let print = fingerprint(&hardware);
        let bytes = packed(print).expect("a factory engine's");
        let text = unpack(&bytes).expect("unpacks");
        println!("{} bytes packed, {} as text", bytes.len(), text.len());
        assert!(bytes.len() * 2 < text.len());
        assert!(EngineMaps::from_text(&text, print).is_some());
        assert_eq!(packed(print ^ 1), None);
    }

    #[test]
    fn stock_maps_are_current() {
        for (hardware, file, text) in stock() {
            let maps = EngineMaps::from_text(text, fingerprint(&hardware));
            assert!(
                maps.is_some(),
                "{file} is out of date: cargo test --profile release-dev bake_stock_maps -- --ignored"
            );
            assert_eq!(maps.unwrap().to_text(&hardware), text);
        }
    }
}
