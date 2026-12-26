//! Playing on a server: the start menu, what's shown while joining or when it fails (the
//! players and leaving are in the central menu), and the players the server puts on the map
//! (`MapCars`). The name tags (`name_tags`) and the chat (`chat`) are plugins of their own,
//! added here. The car comes from the server, which puts it where it chooses.
//!
//! The start menu asks for the name, the password (an account's on the server, none for a
//! guest; never kept) and natively the server's address ("Join server", and "Quit game"); on
//! the web the server is the one the page came from ("Join"). The game has no server of its
//! own: local play is a server on this machine (`tools/dev/run-local.sh`), joined at once with
//! `CAR_SIM_JOIN`.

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
                settings,
                password: String::new(),
            })
            .add_systems(Update, show_on_map)
            .add_systems(PostStartup, join_at_start)
            .add_systems(EguiPrimaryContextPass, menu)
            .add_systems(
                net::client::Leave,
                back_to_start.in_set(net::client::Leaving::Reset),
            );
    }
}

/// `CAR_SIM_JOIN=address` (natively): joins that server at once, by the name last given
/// (or "Driver"), as "Join server" does, without the start menu (`tools/dev/run-local.sh`:
/// a server of one's own).
fn join_at_start(mut commands: Commands, mut menu: ResMut<Menu>) {
    if cfg!(target_arch = "wasm32") {
        return;
    }
    let Some(address) = std::env::var("CAR_SIM_JOIN")
        .ok()
        .filter(|a| !a.trim().is_empty())
    else {
        return;
    };
    let name = menu.settings.name.trim();
    let name = if name.is_empty() { "Driver" } else { name };
    let link = net::connect(&address);
    commands.insert_resource(Connection::join(link, name, "", &address));
    menu.open = false;
}

/// Off the server: the start menu, as at the start.
fn back_to_start(mut menu: ResMut<Menu>) {
    menu.open = true;
}

/// The start menu.
#[derive(Resource)]
pub struct Menu {
    pub open: bool,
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
            // On a streamed map, while our car waits for the ground round it.
            Status::Joined { .. } => {
                if let Some(Progress::Ground { here, wanted }) = connection.map_progress() {
                    panel("Joining").show(ctx, |ui| ground(ui, here, wanted));
                }
            }
            Status::Joining => {
                panel("Joining").show(ctx, |ui| {
                    kit::note(ui, &format!("Joining {} …", menu.settings.address));
                    // Getting onto the server's map.
                    match connection.map_progress() {
                        None => {}
                        Some(Progress::Finding) => kit::note(ui, "Fetching the server's map …"),
                        Some(Progress::Loading) => kit::note(ui, "Loading the map …"),
                        Some(Progress::Ground { here, wanted }) => ground(ui, here, wanted),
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
        // The join button first, so choose joins the last server.
        let joined = ui
            .add_enabled_ui(can_join, |ui| kit::button(ui, join))
            .inner
            .clicked();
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
            let address = &settings.address;
            commands.insert_resource(Connection::join(link, name, password, address));
            menu.open = false;
        }
    });
    Ok(())
}

/// How far the ground round our car is here (streamed: `net::map_stream`).
fn ground(ui: &mut bevy_egui::egui::Ui, here: u32, wanted: u32) {
    let text = "Loading the map around you …";
    if wanted == 0 {
        kit::note(ui, text);
    } else {
        kit::progress(ui, text, here as f32 / wanted as f32);
    }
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
