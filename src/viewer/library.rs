//! The catalogue as the viewer has it: read from its files (`catalogue::open`, as the server
//! reads them) on a thread of its own, again whenever a file changes (`watch`), with what's
//! listed on the left (`Library::groups`) and who uses what worked out once.

use std::collections::BTreeMap;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::Sender;
use std::time::Duration;

use super::figures::{self, Value};
use super::fits::{self, Fits, Uses};
use super::{Page, kind_name, section};
use crate::catalogue::{self, Catalogue, Opened, Shared};
use crate::items::{Does, Kind};

/// How often the folder's looked at for changes.
const LOOK_EVERY: Duration = Duration::from_millis(700);
/// How long it must stay as it is before it's read: many files change at once.
const SETTLED: Duration = Duration::from_millis(200);

/// A catalogue read.
pub struct Library {
    pub opened: Opened,
    /// By the parts' places in `defs`.
    pub uses: Vec<Uses>,
    /// Everything there's a page for, by name.
    pub rows: Vec<Row>,
    /// The rows as they're listed, for each way to browse (`By`).
    pub groups: [Vec<Group>; 4],
}

/// Something to pick on the left.
pub struct Row {
    pub page: Page,
    pub name: String,
    pub id: String,
    /// What the search looks through, in lower case.
    words: String,
}

impl Row {
    /// Whether it's found by `search` (in lower case): every word of it is somewhere.
    pub fn found(&self, search: &str) -> bool {
        search
            .split_whitespace()
            .all(|word| self.words.contains(word))
    }
}

/// A heading on the left: rows under headings of their own.
pub struct Group {
    pub name: String,
    pub subs: Vec<(String, Vec<usize>)>,
}

/// How the parts are listed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum By {
    #[default]
    Kind,
    Maker,
    Car,
    Engine,
}

impl By {
    pub const ALL: [By; 4] = [By::Kind, By::Maker, By::Car, By::Engine];

    pub fn name(self) -> &'static str {
        match self {
            By::Kind => "Kind",
            By::Maker => "Maker",
            By::Car => "Car",
            By::Engine => "Engine",
        }
    }
}

/// Rows under a heading and one below it, in the order they come in.
type Listed = Vec<(String, String, usize)>;

fn grouped(listed: Listed) -> Vec<Group> {
    let mut groups: Vec<Group> = Vec::new();
    for (name, sub, row) in listed {
        let group = match groups.iter().position(|group| group.name == name) {
            Some(i) => &mut groups[i],
            None => {
                groups.push(Group {
                    name,
                    subs: Vec::new(),
                });
                groups.last_mut().expect("one was put there")
            }
        };
        match group.subs.iter_mut().find(|(had, _)| *had == sub) {
            Some((_, rows)) => rows.push(row),
            None => group.subs.push((sub, vec![row])),
        }
    }
    groups
}

impl Library {
    pub fn read(folder: &Path) -> Result<Self, String> {
        let opened = catalogue::open(folder)?;
        for chassis in &opened.catalogue.chassis {
            let model = chassis.body.model;
            if crate::body::Model::get(model).is_none()
                && let Some(text) = catalogue::models::text(model)
            {
                crate::body::Model::keep(model, text)?;
            }
        }
        let uses = fits::uses(&opened.catalogue);
        let (rows, groups) = listed(&opened);
        Ok(Self {
            opened,
            uses,
            rows,
            groups,
        })
    }

    pub fn catalogue(&self) -> &Shared {
        &self.opened.catalogue
    }

    /// The file of the product, trim or family `id`, and its text.
    pub fn file(&self, id: &str) -> Option<(&str, &str)> {
        let path = self.opened.paths.get(id)?;
        self.text(path)
    }

    /// The text of the file at `path`, with its path.
    pub fn text(&self, path: &str) -> Option<(&str, &str)> {
        (self.opened.files.iter())
            .find(|file| file.path == path)
            .map(|file| (file.path.as_str(), file.text.as_str()))
    }

    /// `page`, and the bay to look into there: `<trim>/bay`, or `<engine's code>/<car>` for the
    /// engine in the car.
    pub fn opened(&self, name: &str) -> Option<(Page, Option<super::Look>)> {
        let Some((what, into)) = name.split_once('/') else {
            return Some((self.page(name)?, None));
        };
        if into == "bay" {
            return Some((self.page(what)?, Some(super::Look::Bay)));
        }
        let catalogue = self.catalogue();
        let engine = crate::swaps::whole_engine(catalogue, what)?;
        let car = (catalogue.chassis.iter())
            .position(|chassis| chassis.name.to_lowercase() == into.to_lowercase())?;
        Some((Page::Table, Some(super::Look::Cell(engine, car))))
    }

    /// The page something on the command line means: a part's, trim's, engine family's or
    /// maker's id, a car's name, an engine's code, or `engines` for the table.
    pub fn page(&self, name: &str) -> Option<Page> {
        let lower = name.to_lowercase();
        match lower.as_str() {
            "engines" => return Some(Page::Table),
            "overview" => return Some(Page::Overview),
            _ => {}
        }
        (self.rows.iter())
            .find(|row| row.id.to_lowercase() == lower || row.name.to_lowercase() == lower)
            .map(|row| row.page.clone())
    }
}

/// The folder a file is in.
fn folder(path: &str) -> &str {
    path.split_once('/').map_or("", |(folder, _)| folder)
}

fn listed(opened: &Opened) -> (Vec<Row>, [Vec<Group>; 4]) {
    let catalogue: &Catalogue = &opened.catalogue;
    let mut rows = Vec::new();
    let mut row = |page: Page, name: &str, id: &str, words: &[&str]| {
        rows.push(Row {
            page,
            name: name.into(),
            id: id.into(),
            words: [&[name, id], words].concat().join(" ").to_lowercase(),
        });
        rows.len() - 1
    };
    let maker = |def: &crate::items::PartDef| {
        (def.maker.and_then(|maker| catalogue.makers.get(maker)))
            .map_or("No maker", |maker| maker.name.as_str())
    };
    let folder_of = |id: &str| opened.paths.get(id).map_or("", |path| folder(path));
    let mut by: [Listed; 4] = Default::default();
    let own = |list: &mut Listed, group: &str, sub: &str, row: usize| {
        list.push((group.into(), sub.into(), row));
    };
    // The cars with their trims, the engines with their families, then the parts by their
    // sections; the makers among what they make.
    let mut cars = Vec::new();
    for (c, chassis) in catalogue.chassis.iter().enumerate() {
        let Some(def) = (catalogue.defs.iter()).find(|def| def.does == Does::Chassis(c)) else {
            continue;
        };
        let made_by = maker(def);
        let of = [&*chassis.class, made_by, "car"];
        let car = row(Page::Car(def.id.clone()), &chassis.name, &def.id, &of);
        own(&mut by[0], "Cars", "Cars", car);
        own(&mut by[1], made_by, "Cars", car);
        own(&mut by[2], &chassis.name, "The car and its trims", car);
        for trim in crate::items::trims_of(catalogue, c) {
            let page = Page::Trim(trim.id.clone());
            let trim = row(page, &trim.name, &trim.id, &[made_by, "trim"]);
            own(&mut by[0], "Cars", "Trims", trim);
            own(&mut by[2], &chassis.name, "The car and its trims", trim);
        }
        cars.push((folder_of(&def.id), chassis.name.clone()));
    }
    let mut families = Vec::new();
    for family in &catalogue.families {
        let of = [&*family.about, "engine family"];
        let made = row(
            Page::Family(family.id.clone()),
            &family.name,
            &family.id,
            &of,
        );
        own(&mut by[0], "Engines", "Families", made);
        own(&mut by[3], &family.name, "The family and its engines", made);
        for version in &family.versions {
            let id = format!("engine.{}", version.code.to_lowercase());
            let name = (catalogue.assemblies.iter())
                .find(|assembly| assembly.id == id)
                .map_or(version.code.as_str(), |assembly| assembly.name.as_str());
            let page = Page::Engine(version.code.clone());
            let made = row(page, name, &id, &[&version.code, &family.name, "engine"]);
            own(&mut by[0], "Engines", "Engines", made);
            own(&mut by[3], &family.name, "The family and its engines", made);
        }
        families.push((folder_of(&family.id), family.name.clone()));
    }
    let mut parts: Vec<(usize, &str, String, usize)> = (catalogue.defs.iter().enumerate())
        .filter(|(_, def)| !def.absent && !matches!(def.kind, Kind::Chassis | Kind::Wheel))
        .map(|(d, def)| {
            let (order, section) = section(def.kind);
            (order, section, kind_name(catalogue, def.kind), d)
        })
        .collect();
    parts.sort_by(|a, b| {
        let id = |d: usize| &catalogue.defs[d].id;
        (a.0, &a.2, id(a.3)).cmp(&(b.0, &b.2, id(b.3)))
    });
    for (_, section, kind, d) in parts {
        let def = &catalogue.defs[d];
        let page = Page::Part(def.id.clone());
        let part = row(page, &def.name, &def.id, &[maker(def), &kind]);
        own(&mut by[0], section, &kind, part);
        own(&mut by[1], maker(def), &kind, part);
        let place = folder_of(&def.id);
        for (list, all) in [(2, &cars), (3, &families)] {
            if let Some((_, name)) = all.iter().find(|(folder, _)| *folder == place) {
                own(&mut by[list], name, &kind, part);
            }
        }
    }
    for made in &catalogue.makers {
        let part = row(
            Page::Maker(made.id.clone()),
            &made.name,
            &made.id,
            &["maker"],
        );
        // First under its name.
        by[1].insert(0, (made.name.clone(), "The maker".into(), part));
    }
    let mut groups = by.map(grouped);
    groups[1].sort_by(|a, b| a.name.cmp(&b.name));
    (rows, groups)
}

/// What the reading thread tells the app.
pub enum News {
    /// Files changed: they're being read.
    Reading,
    /// They can't be read; why. What was read before stays up.
    Trouble(String),
    Read(Arc<Library>),
    /// How much of what fits where is worked out.
    Working(usize, usize),
    /// What fits where in the catalogue read last.
    Fits(Arc<Fits>),
}

/// What the files in `folder` are now, as a number: their paths, lengths and times.
fn stamp(folder: &Path) -> u64 {
    fn walk(dir: &Path, hasher: &mut impl Hasher) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        let mut paths: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
        paths.sort();
        for path in paths {
            if path.is_dir() {
                walk(&path, hasher);
            } else if path.extension().is_some_and(|kind| kind == "ron") {
                path.hash(hasher);
                if let Ok(about) = path.metadata() {
                    about.len().hash(hasher);
                    about.modified().ok().hash(hasher);
                }
            }
        }
    }
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    walk(folder, &mut hasher);
    hasher.finish()
}

/// Reads the catalogue in `folder` now and whenever its files change, and tells `news`; for
/// a thread of its own. Ends when nobody listens.
pub fn watch(folder: &Path, news: &Sender<News>) {
    let mut had = None;
    loop {
        let mut now = stamp(folder);
        if had != Some(now) {
            loop {
                std::thread::sleep(SETTLED);
                let then = std::mem::replace(&mut now, stamp(folder));
                if then == now {
                    break;
                }
            }
            had = Some(now);
            if tell(folder, news).is_none() {
                return;
            }
        }
        std::thread::sleep(LOOK_EVERY);
    }
}

/// Reads it once and tells all there is to tell; none: nobody listens.
fn tell(folder: &Path, news: &Sender<News>) -> Option<()> {
    news.send(News::Reading).ok()?;
    // (Whatever a file does to the loader, the viewer goes on.)
    let read = std::panic::catch_unwind(|| Library::read(folder));
    let library = match read {
        Ok(Ok(library)) => Arc::new(library),
        Ok(Err(why)) => return news.send(News::Trouble(why)).ok(),
        Err(_) => {
            let why = "The loader itself failed on these files (the terminal says where)";
            return news.send(News::Trouble(why.into())).ok();
        }
    };
    news.send(News::Read(library.clone())).ok()?;
    let fits = fits::all(library.catalogue(), |done, of| {
        news.send(News::Working(done, of)).ok();
    });
    news.send(News::Fits(Arc::new(fits))).ok()
}

/// A file's figures: what its `data` says (all of it, where it has none: a trim's, a maker's),
/// the envelope's box, mass and price before them; and the comment at its top.
pub fn figures_of(text: &str) -> (String, String, Vec<figures::Entry>) {
    let (about, value) = figures::read(text);
    let Some(Value::Group(kind, entries)) = value else {
        return (about, String::new(), Vec::new());
    };
    let whole = Value::Group(kind.clone(), entries);
    let mut out = Vec::new();
    for key in ["packed", "mass", "price"] {
        out.extend(whole.get(key).cloned());
    }
    match whole.get("data") {
        Some(data) => {
            if let Value::Group(_, entries) = &data.value {
                out.extend(entries.iter().cloned());
            }
        }
        None => {
            if let Value::Group(_, entries) = &whole {
                let shown = |entry: &&figures::Entry| {
                    !matches!(entry.key.as_deref(), Some("packed" | "mass" | "price"))
                };
                out.extend(entries.iter().filter(shown).cloned());
            }
        }
    }
    (about, kind, out)
}

/// Where each of `values` is found, in order.
pub fn indexed<K: Ord, V>(values: impl IntoIterator<Item = (K, V)>) -> BTreeMap<K, Vec<V>> {
    let mut all: BTreeMap<K, Vec<V>> = BTreeMap::new();
    for (key, value) in values {
        all.entry(key).or_default().push(value);
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::viewer::subject;

    fn repo() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("catalogue")
    }

    /// Every part, car and engine is listed, once under each way to browse at most, and has
    /// something to show or a reason why there's nothing.
    #[test]
    fn everything_is_listed_and_has_a_picture_or_a_reason() {
        let library = Library::read(&repo()).unwrap_or_else(|why| panic!("{why}"));
        let catalogue = library.catalogue();
        for (def, d) in catalogue.defs.iter().zip(0..) {
            if def.absent || def.kind == Kind::Wheel {
                continue;
            }
            let page = library.page(&def.id);
            assert!(page.is_some(), "{}", def.id);
            for variant in 0..def.variants.len().max(1) {
                let subject = subject::of_part(&library, d, variant);
                if let subject::Subject::None(why) = subject {
                    assert!(!why.is_empty(), "{}", def.id);
                }
            }
        }
        for groups in &library.groups {
            let mut seen = Vec::new();
            for row in groups
                .iter()
                .flat_map(|group| &group.subs)
                .flat_map(|s| &s.1)
            {
                assert!(!seen.contains(row), "{}", library.rows[*row].id);
                seen.push(*row);
            }
        }
        assert_eq!(library.page("b16"), None);
        assert_eq!(library.page("engine.b16"), Some(Page::Engine("B16".into())));
        assert_eq!(library.page("Vireo"), Some(Page::Car("vireo".into())));
        let row = (library.rows.iter())
            .find(|row| row.id == "vireo.bonnet")
            .unwrap();
        assert!(row.found("vireo bonnet") && !row.found("vireo door"));
    }

    /// A file changed is read again; a mistake is told with the file's name, and the
    /// catalogue read before isn't taken back.
    #[test]
    fn a_change_is_read_again_and_a_mistake_is_told() {
        let folder = std::env::temp_dir().join(format!("viewer-{}", std::process::id()));
        fn copy(from: &Path, to: &Path) {
            std::fs::create_dir_all(to).unwrap();
            for entry in std::fs::read_dir(from).unwrap().flatten() {
                let to = to.join(entry.file_name());
                match entry.path().is_dir() {
                    true => copy(&entry.path(), &to),
                    false => _ = std::fs::copy(entry.path(), to).unwrap(),
                }
            }
        }
        copy(&repo(), &folder);
        let (send, news) = std::sync::mpsc::channel();
        let watched = folder.clone();
        std::thread::spawn(move || watch(&watched, &send));
        let next = |wanted: fn(&News) -> bool| {
            loop {
                let one = news.recv_timeout(Duration::from_secs(60)).expect("news");
                if wanted(&one) {
                    return one;
                }
            }
        };
        next(|news| matches!(news, News::Fits(_)));
        let bonnet = folder.join("vireo/bonnet.ron");
        let text = std::fs::read_to_string(&bonnet).unwrap();
        std::fs::write(&bonnet, text.replace("mass: 12.0", "mass: heavy")).unwrap();
        let News::Trouble(why) = next(|news| !matches!(news, News::Reading)) else {
            panic!("it read a mistake");
        };
        assert!(why.contains("vireo/bonnet.ron"), "{why}");
        std::fs::write(&bonnet, text.replace("\"Bonnet\"", "\"Longer bonnet\"")).unwrap();
        let News::Read(library) = next(|news| !matches!(news, News::Reading)) else {
            panic!("it doesn't read what's mended");
        };
        assert!(library.page("longer bonnet").is_some());
        drop(news);
        std::fs::remove_dir_all(&folder).ok();
    }
}
