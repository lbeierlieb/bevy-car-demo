//! The engine maps the server bakes: those of the players' cars and of the builds they try at the
//! dyno (`trials`), and of the AI drivers' cars. One queue for the whole server (user's decision): at
//! most `MOST_RUNNING` at once, at the lowest priority, the rest in the order they were asked for.
//! Whoever wants maps keeps a `Ticket`; a bake nobody has a ticket for any more is dropped, a running
//! one stopped. A player has one for their car and one for what they try at most (their newest: the old
//! ticket goes), and `A_DAY` bakes a day (user's decision).
//!
//! Finished maps are kept in memory (the last `KEPT`) and, with a folder (`--maps-dir`), on disk within
//! `ON_DISK`, those used longest ago going first. They're found by the hardware's fingerprint, which the
//! bake's own code is part of, so files of an older server are never taken for these.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use bevy::prelude::*;

use crate::physics::engine::hardware::EngineHardware;
use crate::physics::engine::maps::{Bake, EngineMaps, bakes_here, fingerprint};
use crate::physics::engine::store;

/// Bakes running at once, over all players.
pub const MOST_RUNNING: usize = 2;
/// How many bakes a player has the server do in a day (UTC).
pub const A_DAY: u32 = 60;
/// How many engines' maps are kept in memory.
const KEPT: usize = 256;
/// How much of the disk the maps kept there take at most (bytes).
const ON_DISK: u64 = 64 << 20;
/// How many of the grid's points are baked between two looks whether anyone still wants the maps.
const BATCH: usize = 256;
/// For how many of the server's frames an AI driver's engine is baked on without being asked for again.
const PATIENCE: u64 = 600;

/// Maps with their text packed for the games that ask (`store::packed`'s form).
pub type Baked = (EngineMaps, Vec<u8>);

/// Maps being baked on a thread of their own: there once done. The thread stops when it's the only one
/// that has it.
pub type Baking = Arc<Mutex<Option<Baked>>>;

/// What starts a bake (tests put in one they finish by hand).
pub type Start = Box<dyn Fn(EngineHardware, Option<PathBuf>) -> Baking + Send + Sync>;

/// Wanting the maps with a fingerprint: they're baked while someone has it.
#[derive(Clone, Debug)]
pub struct Ticket {
    pub print: u64,
    _wanted: Arc<()>,
}

/// A bake waiting or running.
struct Order {
    print: u64,
    hardware: EngineHardware,
    wanted: std::sync::Weak<()>,
    /// The player it's counted for (`Shadow::who`), if it's one's.
    who: Option<String>,
    baking: Option<Baking>,
}

/// Engine maps the server has baked, by their hardware's fingerprint, and those it's to bake.
#[derive(Resource)]
pub struct BakedMaps {
    maps: HashMap<u64, (Baked, u64)>,
    /// In the order they were asked for.
    orders: Vec<Order>,
    /// The AI drivers' tickets, and when each was last asked for.
    ahead: HashMap<u64, (Ticket, u64)>,
    /// Frames counted (`run`), for what was used last.
    now: u64,
    start: Start,
    folder: Option<PathBuf>,
    /// The fingerprints of the maps in the folder.
    on_disk: HashSet<u64>,
    /// The day (since 1970), and how many bakes each player has had started in it.
    day: (u64, HashMap<String, u32>),
}

impl Default for BakedMaps {
    fn default() -> Self {
        Self {
            maps: HashMap::new(),
            orders: Vec::new(),
            ahead: HashMap::new(),
            now: 0,
            start: Box::new(bake),
            folder: None,
            on_disk: HashSet::new(),
            day: (0, HashMap::new()),
        }
    }
}

fn today() -> u64 {
    (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH))
        .map_or(0, |time| time.as_secs() / 86_400)
}

impl BakedMaps {
    /// Bakes started by `start`.
    #[cfg(test)]
    pub fn started_by(start: Start) -> Self {
        Self {
            start,
            ..Self::default()
        }
    }

    /// Keeps the maps baked in `folder` (made if it isn't there) too, and takes those that are there.
    pub fn keep_in(&mut self, folder: &Path) -> Result<(), String> {
        std::fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
        let files = std::fs::read_dir(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
        self.on_disk = (files.filter_map(|file| print_of(&file.ok()?.path()))).collect();
        self.folder = Some(folder.to_path_buf());
        Ok(())
    }

    /// Whether the maps of `hardware` are there without a bake, or in the folder.
    pub fn at_hand(&self, hardware: &EngineHardware) -> bool {
        let print = fingerprint(hardware);
        store::is_stock(hardware)
            || self.maps.contains_key(&print)
            || self.on_disk.contains(&print)
            || self.orders.iter().any(|order| order.print == print)
    }

    /// Why `who` can't have another engine's maps baked today, if they can't.
    pub fn too_many(&self, who: Option<&str>) -> Option<String> {
        let (day, counts) = &self.day;
        let had = who.and_then(|who| counts.get(who)).copied().unwrap_or(0);
        let waiting = self.orders.iter();
        let waiting = waiting.filter(|order| order.baking.is_none() && order.who.as_deref() == who);
        let all = had + waiting.count() as u32;
        (*day == today() && who.is_some() && all >= A_DAY).then(|| {
            format!(
                "The server has worked out {A_DAY} engines for you today: anything that changes \
                 the engine's insides or its header has to wait until tomorrow"
            )
        })
    }

    /// Asks for the maps of `hardware`, for the player `who` (none: the server's own). They're there
    /// (`maps`) some time after, while the ticket is kept.
    pub fn want(&mut self, hardware: &EngineHardware, who: Option<&str>) -> Ticket {
        let print = fingerprint(hardware);
        let wanted = Arc::new(());
        if let Some(order) = self.orders.iter_mut().find(|order| order.print == print) {
            let _wanted = order.wanted.upgrade().unwrap_or(wanted);
            order.wanted = Arc::downgrade(&_wanted);
            return Ticket { print, _wanted };
        }
        self.orders.push(Order {
            print,
            hardware: hardware.clone(),
            wanted: Arc::downgrade(&wanted),
            who: who.map(str::to_string),
            baking: None,
        });
        let _wanted = wanted;
        Ticket { print, _wanted }
    }

    /// Whether the maps with fingerprint `print` are asked for and not there yet.
    pub fn coming(&self, print: u64) -> bool {
        self.orders.iter().any(|order| order.print == print)
    }

    /// How many bakes come before `ticket`'s (none: it's running, or done).
    pub fn before(&self, ticket: &Ticket) -> usize {
        let at = (self.orders.iter()).position(|order| order.print == ticket.print);
        match at {
            Some(at) if self.orders[at].baking.is_none() => {
                (self.orders[..at]
                    .iter()
                    .filter(|o| o.baking.is_none())
                    .count())
                    + self.running().saturating_sub(MOST_RUNNING - 1)
            }
            _ => 0,
        }
    }

    /// How many bakes are running.
    pub fn running(&self) -> usize {
        self.orders.iter().filter(|o| o.baking.is_some()).count()
    }

    /// Whether a car built of `hardware` (with the fingerprint `print`) has its engine's maps: stock,
    /// baked here, or (asking for them if they aren't) not yet. (An AI driver's, picked in a race's
    /// lobby, which asks again and again.)
    pub fn ready(&mut self, print: u64, hardware: &EngineHardware) -> bool {
        if self.maps.contains_key(&print) || store::is_stock(hardware) {
            return true;
        }
        let ticket = match self.ahead.remove(&print) {
            Some((ticket, _)) => ticket,
            None => self.want(hardware, None),
        };
        self.ahead.insert(print, (ticket, self.now));
        false
    }

    /// The packed text of the maps with `fingerprint`, if they were baked here.
    pub fn packed(&self, fingerprint: u64) -> Option<Vec<u8>> {
        let ((_, packed), _) = self.maps.get(&fingerprint)?;
        Some(packed.clone())
    }

    pub fn maps(&mut self, fingerprint: u64) -> Option<EngineMaps> {
        let ((maps, _), used) = self.maps.get_mut(&fingerprint)?;
        *used = self.now;
        Some(maps.clone())
    }

    /// Between server frames: what's baked is kept, what nobody wants any more dropped, and the next
    /// ones started.
    pub fn go_on(&mut self) {
        self.now += 1;
        let now = self.now;
        self.ahead.retain(|_, (_, asked)| *asked + PATIENCE > now);
        let maps = &mut self.maps;
        let mut on_disk = self.folder.is_some().then_some(&mut self.on_disk);
        self.orders.retain(|order| {
            let done = (order.baking.as_ref())
                .and_then(|baking| baking.lock().ok().and_then(|mut done| done.take()));
            if let Some(done) = done {
                info!("Baked an engine's maps ({:016x})", order.print);
                maps.insert(order.print, (done, now));
                if let Some(on_disk) = &mut on_disk {
                    on_disk.insert(order.print);
                }
                return false;
            }
            order.wanted.strong_count() > 0
        });
        while self.maps.len() > KEPT {
            let oldest = self.maps.iter().min_by_key(|(_, (_, used))| *used);
            let Some(&oldest) = oldest.map(|(print, _)| print) else {
                break;
            };
            self.maps.remove(&oldest);
        }
        while self.running() < MOST_RUNNING {
            let Some(order) = self.orders.iter_mut().find(|order| order.baking.is_none()) else {
                break;
            };
            info!("Baking an engine's maps ({:016x})", order.print);
            order.baking = Some((self.start)(order.hardware.clone(), self.folder.clone()));
            let kept = self.on_disk.contains(&order.print);
            if let Some(who) = order.who.as_ref().filter(|_| !kept) {
                let today = today();
                if self.day.0 != today {
                    self.day = (today, HashMap::new());
                }
                *self.day.1.entry(who.clone()).or_default() += 1;
            }
        }
    }
}

/// The maps of `hardware`, from `folder` if they're there, else baked (and put there), on a thread of
/// their own at the lowest priority.
fn bake(hardware: EngineHardware, folder: Option<PathBuf>) -> Baking {
    let baking = Baking::default();
    let done = baking.clone();
    std::thread::spawn(move || {
        lowest_priority();
        bakes_here();
        let print = fingerprint(&hardware);
        let kept = folder.as_deref().and_then(|folder| read(folder, print));
        let baked = match kept {
            Some(kept) => kept,
            None => {
                let mut bake = Bake::new(&hardware);
                let maps = loop {
                    if Arc::strong_count(&done) == 1 {
                        info!("Nobody wants the maps any more ({print:016x})");
                        return;
                    }
                    if let Some(maps) = bake.advance(BATCH) {
                        break maps;
                    }
                };
                let packed = store::pack(&maps.to_text(&hardware));
                if let Some(folder) = &folder {
                    write(folder, print, &packed);
                }
                (maps, packed)
            }
        };
        if let Ok(mut done) = done.lock() {
            *done = Some(baked);
        }
    });
    baking
}

/// The file the maps with fingerprint `print` are in.
fn file(folder: &Path, print: u64) -> PathBuf {
    folder.join(format!("{print:016x}.maps"))
}

/// Whose maps `file` has, by its name.
fn print_of(file: &Path) -> Option<u64> {
    let named = file.file_name()?.to_str()?.strip_suffix(".maps")?;
    u64::from_str_radix(named, 16).ok()
}

/// The maps kept in `folder`, now used.
fn read(folder: &Path, print: u64) -> Option<Baked> {
    let path = file(folder, print);
    let packed = std::fs::read(&path).ok()?;
    let maps = EngineMaps::from_text(&store::unpack(&packed)?, print)?;
    // (By when it was last written the oldest go: `write`.)
    let touched = std::fs::File::options().append(true).open(&path);
    let _ = touched.and_then(|file| file.set_modified(std::time::SystemTime::now()));
    Some((maps, packed))
}

/// Keeps `packed` in `folder`, the files used longest ago going until all are within `ON_DISK`.
fn write(folder: &Path, print: u64, packed: &[u8]) {
    let path = file(folder, print);
    // (Whole or not at all, should the server stop meanwhile.)
    let partly = path.with_extension("new");
    let written = std::fs::write(&partly, packed).and_then(|()| std::fs::rename(&partly, &path));
    if let Err(e) = written {
        warn!("The maps weren't kept in {}: {e}", path.display());
    }
    prune(folder, ON_DISK);
}

fn prune(folder: &Path, most: u64) {
    let Ok(files) = std::fs::read_dir(folder) else {
        return;
    };
    let mut files: Vec<(std::time::SystemTime, u64, PathBuf)> = files
        .filter_map(|file| {
            let path = file.ok()?.path();
            print_of(&path)?;
            let about = path.metadata().ok()?;
            Some((about.modified().ok()?, about.len(), path))
        })
        .collect();
    files.sort();
    let mut all: u64 = files.iter().map(|(_, size, _)| size).sum();
    for (_, size, path) in files {
        if all <= most {
            break;
        }
        all -= size;
        let _ = std::fs::remove_file(path);
    }
}

/// This thread (and those it starts) at the lowest priority: they get what the server's cars leave of
/// the processor.
pub fn lowest_priority() {
    #[cfg(target_os = "linux")]
    {
        unsafe extern "C" {
            fn setpriority(which: i32, who: u32, prio: i32) -> i32;
        }
        const PRIO_PROCESS: i32 = 0;
        // On Linux the nice value is the thread's, and `who` 0 is the calling thread; the threads it
        // starts inherit it.
        // SAFETY: setpriority takes plain integers and changes nothing in this process' memory.
        let result = unsafe { setpriority(PRIO_PROCESS, 0, 19) };
        if result != 0 {
            warn!("Couldn't lower the baking thread's priority");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type Started = Arc<Mutex<Vec<(EngineHardware, Baking)>>>;

    fn by_hand() -> (BakedMaps, Started) {
        let started = Started::default();
        let all = started.clone();
        let baked = BakedMaps::started_by(Box::new(move |hardware, _| {
            let baking = Baking::default();
            all.lock().unwrap().push((hardware, baking.clone()));
            baking
        }));
        (baked, started)
    }

    /// The test engine with its primaries `mm` wide.
    fn engine(mm: f64) -> EngineHardware {
        let mut hardware = EngineHardware::default();
        hardware.exhaust.manifold.primary_bore = mm;
        hardware
    }

    fn finish(started: &Started, n: usize) {
        let (hardware, baking) = started.lock().unwrap()[n].clone();
        let maps = EngineMaps::blank();
        let packed = store::pack(&maps.to_text(&hardware));
        *baking.lock().unwrap() = Some((maps, packed));
    }

    #[test]
    fn two_bake_at_a_time_and_what_nobody_wants_goes() {
        let (mut baked, started) = by_hand();
        let count = |started: &Started| started.lock().unwrap().len();
        let mut tickets: Vec<Ticket> = (0..4)
            .map(|n| baked.want(&engine(40.0 + f64::from(n)), Some("anna")))
            .collect();
        baked.go_on();
        assert_eq!((baked.running(), count(&started)), (2, 2));
        assert_eq!(baked.before(&tickets[1]), 0);
        assert!(baked.before(&tickets[2]) < baked.before(&tickets[3]));
        // The same engine wanted twice is baked once, and on while one of the two wants it.
        let twin = baked.want(&engine(40.0), Some("ben"));
        tickets.remove(0);
        // The one after next isn't wanted any more: never started; nor the second: stopped.
        tickets.remove(2);
        tickets.remove(0);
        baked.go_on();
        assert_eq!((baked.running(), count(&started)), (2, 3));
        assert_eq!(Arc::strong_count(&started.lock().unwrap()[1].1), 1);
        finish(&started, 0);
        finish(&started, 2);
        baked.go_on();
        assert_eq!(baked.running(), 0);
        assert!(baked.maps(twin.print).is_some() && baked.maps(tickets[0].print).is_some());
        assert!(baked.at_hand(&engine(40.0)) && !baked.at_hand(&engine(43.0)));
    }

    #[test]
    fn a_player_has_so_many_bakes_a_day() {
        let (mut baked, started) = by_hand();
        for n in 0..A_DAY {
            assert_eq!(baked.too_many(Some("anna")), None, "{n}");
            let _ticket = baked.want(&engine(30.0 + f64::from(n) / 10.0), Some("anna"));
            baked.go_on();
            finish(&started, n as usize);
            baked.go_on();
        }
        assert!(baked.too_many(Some("anna")).is_some());
        assert!(baked.too_many(Some("ben")).is_none() && baked.too_many(None).is_none());
        // Tomorrow they start afresh.
        baked.day.0 -= 1;
        assert_eq!(baked.too_many(Some("anna")), None);
    }

    #[test]
    fn maps_are_kept_on_disk_within_a_size() {
        let folder = std::env::temp_dir().join(format!("car-sim-bakes-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let hardware = engine(41.0);
        let print = fingerprint(&hardware);
        let packed = store::pack(&EngineMaps::blank().to_text(&hardware));
        write(&folder, print, &packed);
        let mut baked = BakedMaps::default();
        baked.keep_in(&folder).unwrap();
        assert!(baked.at_hand(&hardware));
        assert!(read(&folder, print).is_some_and(|(_, text)| text == packed));
        assert!(read(&folder, print + 1).is_none());
        // Taken from there without a bake.
        let ticket = baked.want(&hardware, Some("anna"));
        while baked.maps(ticket.print).is_none() {
            baked.go_on();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(baked.day.1.is_empty());
        // The one used longest ago goes first.
        std::fs::write(file(&folder, 7), vec![0; 100]).unwrap();
        prune(&folder, packed.len() as u64);
        assert!(!file(&folder, print).exists() || !file(&folder, 7).exists());
        prune(&folder, 0);
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 0);
        std::fs::remove_dir(&folder).unwrap();
    }
}
