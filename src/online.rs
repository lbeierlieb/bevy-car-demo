//! Playing alone or on a server: the start menu (name, password, server address, "Play
//! alone", "Join server"; on the web only the name, password and "Join", for the server the
//! page came from; the password is an account's on the server, none for a guest, and never
//! kept; alone is joining the game's own server, `net::local`; natively "Quit game"),
//! what's shown while
//! joining or when it fails (the players and leaving are in
//! the central menu), name tags (`name_tags`), and the players the
//! server puts on the map (`MapCars`), and the chat (`chat`). Joined, the car is put in a lane near the spawn
//! point, in a spot of its own (by player number).

use bevy::app::AppExit;
use bevy::prelude::*;
use bevy_egui::{EguiContexts, EguiPrimaryContextPass};

use crate::car::SETTINGS;
use crate::catalogue::Current;
use crate::help::Intro;
use crate::map::{MapCar, MapCars};
use crate::menu::kit::{self, Panel, rank};
use crate::name_tags::NameTagPlugin;
use crate::net::map_file::Progress;
use crate::net::{self, Connection, Status};
use crate::terrain::Terrain;
use crate::traffic::network::{Leg, Network};

/// Spots for joining cars in the lanes near the spawn point: how many, at least how far
/// apart, and within how far of it (m).
const SPOTS: usize = 16;
const SPACING: f32 = 15.0;
pub const SPOT_RANGE: f32 = 400.0;
/// The Windows build's zip, beside the web version's page (relative to it).
#[cfg(target_arch = "wasm32")]
const WINDOWS_ZIP: &str = "car-sim-windows.zip";

pub struct OnlinePlugin;

impl Plugin for OnlinePlugin {
    fn build(&self, app: &mut App) {
        let settings = Settings::load();
        app.add_plugins((crate::chat::ChatPlugin, NameTagPlugin))
            .insert_resource(Menu {
                open: true,
                alone: false,
                settings,
                password: String::new(),
            })
            .add_systems(Update, show_on_map)
            .add_systems(EguiPrimaryContextPass, menu)
            .add_systems(
                net::client::Leave,
                back_to_start.in_set(net::client::Leaving::Reset),
            );
    }
}

/// Off the server: the start menu, as at the start.
fn back_to_start(mut menu: ResMut<Menu>) {
    menu.open = true;
    menu.alone = false;
}

/// The start menu.
#[derive(Resource)]
pub struct Menu {
    pub open: bool,
    /// Whether the server joined is the game's own (playing alone).
    pub alone: bool,
    settings: Settings,
    /// The account's password, for joining (never kept).
    password: String,
}

impl Menu {
    /// The player's name.
    pub fn name(&self) -> &str {
        &self.settings.name
    }
}

/// Plays alone: starts the game's own server and joins it.
#[cfg(not(target_arch = "wasm32"))]
pub fn play_alone(commands: &mut Commands, menu: &mut Menu, terrain: &Terrain) {
    play_alone_with(commands, menu, terrain, net::local::TRAFFIC);
}

/// The same with `traffic` cars of traffic (the screenshots' `TRAFFIC`).
#[cfg(not(target_arch = "wasm32"))]
pub fn play_alone_with(
    commands: &mut Commands,
    menu: &mut Menu,
    terrain: &Terrain,
    traffic: usize,
) {
    let name = menu.settings.name.trim();
    // The name given without one.
    let name = if name.is_empty() { "Driver" } else { name };
    commands.insert_resource(Connection::new(net::local::start(traffic), name, terrain));
    menu.open = false;
    menu.alone = true;
}

/// The player's name and the server last joined, kept between runs
/// (`~/.config/car-sim/settings/online.cfg`).
#[derive(Clone, Debug, Default, PartialEq)]
struct Settings {
    name: String,
    address: String,
}

impl Settings {
    fn load() -> Self {
        let mut settings = Self::default();
        for line in SETTINGS.load("online").unwrap_or_default().lines() {
            match line.split_once(' ') {
                Some(("name", name)) => settings.name = name.trim().to_string(),
                Some(("address", address)) => settings.address = address.trim().to_string(),
                _ => {}
            }
        }
        // On the web, always the server the page came from.
        #[cfg(target_arch = "wasm32")]
        {
            settings.address = net::web::page_host().unwrap_or_default();
        }
        settings
    }

    fn save(&self) {
        let text = format!("name {}\naddress {}\n", self.name, self.address);
        if let Err(e) = SETTINGS.save("online", &text) {
            warn!("Couldn't save the online settings: {e}");
        }
    }
}

fn menu(
    mut commands: Commands,
    mut contexts: EguiContexts,
    mut menu: ResMut<Menu>,
    terrain: Res<Terrain>,
    connection: Option<Res<Connection>>,
    intro: Option<Res<Intro>>,
    mut exit: MessageWriter<AppExit>,
) -> Result {
    // After the quick start.
    if intro.is_some_and(|intro| intro.open) {
        return Ok(());
    }
    let ctx = contexts.ctx_mut()?;
    let panel = |title| {
        Panel::new("start menu", title)
            .rank(rank::START)
            .width(460.0)
            .back(None)
    };
    if let Some(connection) = connection {
        match connection.status.clone() {
            Status::Joined { .. } => {}
            Status::Joining => {
                let title = if menu.alone { "Starting" } else { "Joining" };
                panel(title).show(ctx, |ui| {
                    let what = if menu.alone {
                        "Starting the game …".to_string()
                    } else {
                        format!("Joining {} …", menu.settings.address)
                    };
                    kit::note(ui, &what);
                    // On another map than the server's: getting it.
                    let mb = |bytes: u32| f64::from(bytes) / 1e6;
                    match connection.map_progress() {
                        None => {}
                        Some(Progress::Finding) => kit::note(ui, "Looking for the server's map …"),
                        Some(Progress::Downloading { done, size }) => kit::progress(
                            ui,
                            &format!("Downloading the map: {:.1} of {:.1} MB", mb(done), mb(size)),
                            done as f32 / size as f32,
                        ),
                        Some(Progress::Loading) => kit::note(ui, "Loading the map …"),
                    }
                    if kit::button(ui, "Cancel").clicked() {
                        net::client::leave(&mut commands);
                    }
                });
            }
            Status::Refused(why) | Status::Lost(why) => {
                panel("Not on the server").show(ctx, |ui| {
                    kit::note(ui, &why);
                    if kit::button(ui, "Back").clicked() {
                        net::client::leave(&mut commands);
                    }
                });
            }
        }
        return Ok(());
    }
    if !menu.open {
        return Ok(());
    }
    let menu = &mut *menu;
    panel("Car Sim").show(ctx, |ui| {
        let settings = &mut menu.settings;
        let can_join = !settings.address.trim().is_empty() && !settings.name.trim().is_empty();
        // On the web, the page came from the server: always online.
        let web = cfg!(target_arch = "wasm32");
        let join = if web { "Join" } else { "Join server" };
        // The join button first, so choose alone joins the last server.
        let joined = ui
            .add_enabled_ui(can_join, |ui| kit::button(ui, join))
            .inner
            .clicked();
        let alone = !web && kit::button(ui, "Play alone").clicked();
        kit::section(ui, "Your name");
        kit::text_field(ui, &mut settings.name, "", 1);
        kit::section(ui, "Password");
        kit::password_field(ui, &mut menu.password, "None: as a guest");
        // On the web, the page's server is joined: no address to give.
        if !web {
            kit::section(ui, "Server");
            kit::text_field(ui, &mut settings.address, "cars.example.org", 1);
        }
        if !can_join {
            kit::note(ui, "Give your name and a server's address to join it.");
        }
        if !web && kit::button(ui, "Quit game").clicked() {
            exit.write(AppExit::Success);
        }
        // The server's web site offers the Windows build beside the page (`nix/module.nix`).
        #[cfg(target_arch = "wasm32")]
        if kit::button(ui, "Download the Windows build").clicked()
            && let Some(window) = web_sys::window()
        {
            let _ = window.open_with_url_and_target(WINDOWS_ZIP, "_self");
        }
        if joined {
            settings.save();
            let link = net::connect(&settings.address);
            let (name, password) = (settings.name.trim(), &menu.password);
            commands.insert_resource(Connection::login(link, name, password, &terrain));
            menu.open = false;
            menu.alone = false;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if alone {
            play_alone(&mut commands, menu, &terrain);
        }
        #[cfg(target_arch = "wasm32")]
        let _ = alone;
    });
    Ok(())
}

/// Where player `you` starts on joining a server whose players start at `spawn`: a lane
/// spot near it by their number.
pub fn join_spot(
    terrain: &Terrain,
    network: &Network,
    spawn: &crate::terrain::Spawn,
    you: net::protocol::PlayerId,
) -> Option<(Vec2, f32)> {
    let (start, _) = terrain.road_spawns(spawn, 1, 0.0)[0];
    let spots = lane_spots(network, start, SPOT_RANGE, SPOTS);
    spots.get(you as usize % spots.len().max(1)).copied()
}

/// The other players the server tells us of, on the map.
fn show_on_map(
    connection: Option<Res<Connection>>,
    catalogue: Option<Res<Current>>,
    time: Res<Time<Real>>,
    mut map: ResMut<MapCars>,
) {
    let (Some(connection), Some(catalogue)) = (connection, catalogue) else {
        if !map.0.is_empty() {
            map.0.clear();
        }
        return;
    };
    let now = time.elapsed_secs_f64();
    map.0 = connection
        .on_map(now)
        .map(|player| {
            let [r, g, b] =
                (catalogue.paints.get(player.paint)).map_or([0.5; 3], |paint| paint.color);
            MapCar {
                at: player.position,
                forward: player.forward,
                color: Color::srgb(r, g, b),
                label: (connection.players.get(&player.id).cloned())
                    .or_else(|| {
                        let name = connection.bots.get(&player.id)?;
                        Some(crate::events::racing::marked(name, true))
                    })
                    .unwrap_or_default(),
            }
        })
        .collect();
}

/// Up to `count` places in the lanes (not on bridges or single-lane roads), facing the way
/// they may be driven, within `range` of `start`, nearest
/// first, at least `SPACING` apart, as (position in xz, yaw facing along the lane): for
/// joining cars by the spawn point, and for an event's players by its marker.
pub fn lane_spots(network: &Network, start: Vec2, range: f32, count: usize) -> Vec<(Vec2, f32)> {
    let mut candidates = Vec::new();
    for (e, edge) in network.edges.iter().enumerate() {
        for forward in [true, false] {
            let leg = Leg {
                edge: e as u32,
                forward,
            };
            let lane = network.lane(leg);
            let mut s = SPACING / 2.0;
            while s < lane.length() && !edge.bridge && !edge.single && network.legal(leg) {
                let p = lane.point(s);
                if p.distance(start) < range {
                    let d = lane.direction(s);
                    candidates.push((p, (-d.x).atan2(-d.y)));
                }
                s += SPACING;
            }
        }
    }
    candidates.sort_by(|a, b| a.0.distance(start).total_cmp(&b.0.distance(start)));
    let mut spots: Vec<(Vec2, f32)> = Vec::new();
    for spot in candidates {
        if spots.len() < count && spots.iter().all(|s| s.0.distance(spot.0) >= SPACING) {
            spots.push(spot);
        }
    }
    spots
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain::Spawn;

    #[test]
    fn joining_cars_get_spots_of_their_own() {
        let terrain = Terrain::baked();
        let (start, _) = terrain.road_spawns(&Spawn::DEFAULT, 1, 0.0)[0];
        let spots = lane_spots(&Network::new(&terrain), start, SPOT_RANGE, SPOTS);
        assert_eq!(spots.len(), SPOTS);
    }
}
