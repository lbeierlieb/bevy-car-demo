//! Makes the cfgs `server` and `editors`: the features of those names, natively
//! only (the web has none of them, whatever the features say). And puts the icon
//! (`assets/icon/car-sim.ico`, see `src/icon.rs`) into the Windows executable, with
//! mingw's `windres` (the Nix package's cross toolchain has it); no icon for any other
//! target. For the web's tests, which have no folders to read, it lists the catalogue's
//! files as Rust (`catalogue_files.rs`; nothing else builds it in).

use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

const ICON: &str = "assets/icon/car-sim.ico";

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={ICON}");
    println!("cargo:rerun-if-env-changed=WINDRES");
    let native = env::var("CARGO_CFG_TARGET_ARCH").as_deref() != Ok("wasm32");
    for (cfg, feature) in [("server", "SERVER"), ("editors", "EDITORS")] {
        println!("cargo::rustc-check-cfg=cfg({cfg})");
        if native && env::var_os(format!("CARGO_FEATURE_{feature}")).is_some() {
            println!("cargo::rustc-cfg={cfg}");
        }
    }
    if !native {
        embed_catalogue();
    }
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("gnu") {
        println!("cargo:warning=no icon: only the windows-gnu target embeds it");
        return;
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR"));
    let icon =
        PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR")).join(ICON);
    let script = out.join("icon.rc");
    let icon = icon.to_str().expect("a UTF-8 path").replace('\\', "/");
    std::fs::write(&script, format!("1 ICON \"{icon}\"\n")).expect("writing icon.rc");
    let object = out.join("icon.o");
    let windres = env::var("WINDRES").unwrap_or_else(|_| {
        let arch = env::var("CARGO_CFG_TARGET_ARCH").expect("CARGO_CFG_TARGET_ARCH");
        format!("{arch}-w64-mingw32-windres")
    });
    let status = Command::new(&windres)
        .arg(&script)
        .args(["-O", "coff", "-o"])
        .arg(&object)
        .status()
        .unwrap_or_else(|error| panic!("running {windres} (set WINDRES): {error}"));
    assert!(status.success(), "{windres} failed on {}", script.display());
    // Only the game has the icon; an object given to the linker is linked whole, so the
    // resource section goes in although nothing refers to it.
    println!("cargo:rustc-link-arg-bin=car-sim={}", object.display());
}

/// Writes `catalogue_files.rs`: the `.ron` files of the catalogue and of the tests' own
/// parts, each as (path in its folder, `include_str!`), in the order of their paths (none
/// where the folder isn't there, as in the Nix packages).
fn embed_catalogue() {
    let root = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let mut text = String::new();
    for (name, folder) in [
        ("CATALOGUE", "catalogue"),
        ("TEST_PARTS", "src/catalogue/testdata/parts"),
    ] {
        let dir = root.join(folder);
        if dir.is_dir() {
            println!("cargo:rerun-if-changed={folder}");
        }
        let mut files = Vec::new();
        ron_files(&dir, "", &mut files);
        files.sort();
        text += &format!("pub const {name}: &[(&str, &str)] = &[\n");
        for file in files {
            text += &format!("    ({file:?}, include_str!({:?})),\n", dir.join(&file));
        }
        text += "];\n";
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR"));
    fs::write(out.join("catalogue_files.rs"), text).expect("writing catalogue_files.rs");
}

/// The paths of the `.ron` files in `dir` (at `at` in the folder asked for), with `/`.
fn ron_files(dir: &Path, at: &str, files: &mut Vec<String>) {
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = entry.file_name().into_string().expect("a UTF-8 name");
        if entry.path().is_dir() {
            ron_files(&entry.path(), &format!("{at}{name}/"), files);
        } else if name.ends_with(".ron") {
            files.push(format!("{at}{name}"));
        }
    }
}
