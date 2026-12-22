//! The catalogue viewer (native only): see the cars, engines and parts in the catalogue's
//! files, what they look like and what fits where; files changed are read again. `catalogue
//! [NAME]` opens at a part's id, a car or an engine. `--report` prints it as text instead.

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    use bevy::prelude::*;
    use car_sim::*;

    let mut folder = None;
    let mut open = None;
    let mut report = false;
    let mut args = std::env::args().skip(1);
    let usage = loop {
        match args.next().as_deref() {
            None => break false,
            Some("--catalogue") => match args.next() {
                Some(dir) => folder = Some(std::path::PathBuf::from(dir)),
                None => break true,
            },
            Some("--report") => report = true,
            Some(name) if !name.starts_with('-') && open.is_none() => open = Some(name.to_string()),
            _ => break true,
        }
    };
    if usage {
        eprintln!(
            "Usage: catalogue [--catalogue DIR] [--report] [NAME]\n\
             DIR: the catalogue's folder (by default the one the server takes: catalogue/ here)\n\
             --report: what fits where and what may be a mistake as text, no window\n\
             NAME: what to open at, e.g. vireo.bonnet, Vireo, engine.b16, engines (the table); \
             vireo.1-6/bay (a trim's bay), h50/tessel (an engine in a car's bay)"
        );
        std::process::exit(2);
    }
    let fail = |why: String| -> ! {
        eprintln!("{why}");
        std::process::exit(1)
    };
    let folder = match folder.map_or_else(catalogue::folder, Ok) {
        Ok(folder) => folder,
        Err(why) => fail(why),
    };
    if report {
        match catalogue::open(&folder) {
            Ok(opened) => {
                let fits = viewer::fits::all(&opened.catalogue, |_, _| ());
                print!("{}", viewer::report::report(&opened, &fits));
            }
            Err(why) => fail(why),
        }
        return;
    }
    let mut app = App::new();
    app.add_plugins(default_plugins("Car Sim: Catalogue"));
    app.add_plugins(viewer::ViewerPlugin { folder, open });
    #[cfg(feature = "shot")]
    app.add_plugins(shot::ViewerShotPlugin);
    app.run();
}

#[cfg(target_arch = "wasm32")]
fn main() {}
