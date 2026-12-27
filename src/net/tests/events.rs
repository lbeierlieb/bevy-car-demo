//! A made-up game shown end to end: the game has no code of its own for any event, so
//! whatever the server's view says shows as it says.

use super::*;
use crate::events::rounds::EventMenuAct;
use crate::events::view::{
    self, Act, Cue, HudLine, MapMark, Menu, MenuAct, Object, ObjectKind, Piece, Rgba, Row, Rules,
    Sound, TimerFormat, View,
};
use crate::net::protocol::ToClient;
use bevy_egui::egui;

/// The made-up game's view the server tells every player there, from when it's set on
/// (none: they're out of it), as a game's builders would.
#[derive(Resource, Default)]
struct MadeUp(Option<View>);

/// What players did in the menus, as the server got it.
#[derive(Resource, Default)]
struct Got(Vec<(protocol::PlayerId, MenuAct)>);

fn tell_made_up(
    made_up: Res<MadeUp>,
    mut peers: Query<&mut server::Peer>,
    mut sent: Local<Option<View>>,
) {
    if *sent == made_up.0 {
        return;
    }
    for mut peer in &mut peers {
        if peer.name.is_some() && peer.bot.is_none() {
            peer.tell(&ToClient::EventView(made_up.0.clone().map(Box::new)));
        }
    }
    (*sent).clone_from(&made_up.0);
}

fn got(mut acts: MessageReader<EventMenuAct>, mut got: ResMut<Got>) {
    got.0.extend(acts.read().map(|act| (act.player, act.act)));
}

/// A "cone dash" no game of the server's knows: its menu drawn and acted on, its timer
/// running, its gate in the world, its sound played at its time, its rules followed;
/// all gone once the view is.
#[test]
fn a_made_up_game_shows_as_its_view_says() {
    use crate::events::bar::words_now;
    use crate::events::racing::Banner;
    let listener = LoopbackListener::default();
    let mut server = server(&listener);
    server
        .init_resource::<MadeUp>()
        .init_resource::<Got>()
        .add_systems(Update, (tell_made_up, got));
    let mut anna = player(&listener, "Anna", 0.0);
    anna.add_plugins(bevy::asset::AssetPlugin::default())
        .init_asset::<Mesh>()
        .init_asset::<Image>()
        .init_asset::<StandardMaterial>()
        .add_plugins((
            crate::events::lobby::LobbyPlugin,
            crate::events::bar::BarPlugin,
            crate::events::objects::ObjectsPlugin,
        ))
        .init_resource::<crate::car::Held>()
        .init_resource::<crate::events::Events>()
        .init_resource::<crate::map::MapMarks>()
        .init_resource::<crate::map::MapLines>()
        .init_resource::<crate::map::MapLegend>()
        .insert_resource(crate::audio::effects::Effects::unheard());
    let mut all = [&mut server, &mut anna];
    run(&mut all, 30);
    let from = all[0].world().resource::<Time<Real>>().elapsed_secs_f64();
    let white = Rgba::WHITE;
    let view = View {
        menu: Some(Menu::new(
            7,
            "Cone dash",
            400.0,
            vec![
                Row::section(1, "Cones"),
                Row::button(2, "Dash"),
                Row::toggle(3, "At night", false),
            ],
        )),
        hud: vec![HudLine::new(vec![
            Piece::text("Dashing ", white, 20.0),
            Piece::timer(
                view::Time::server(from),
                false,
                TimerFormat::Tenths,
                white,
                20.0,
            ),
            Piece::new(
                view::PieceKind::Arrow {
                    to: view::Target::Point(Vec2::new(40.0, -30.0)),
                },
                Rgba::rgb(80, 255, 80),
                20.0,
            ),
        ])],
        objects: vec![Object {
            id: 5,
            kind: ObjectKind::Gate {
                at: Vec2::new(0.0, -30.0),
                forward: Vec2::NEG_Y,
                width: 6.0,
                color: Rgba::rgb(200, 0, 255),
            },
        }],
        marks: vec![MapMark::Point {
            at: Vec2::new(0.0, -30.0),
            color: white,
            radius: 4.0,
            label: "Cones".into(),
        }],
        rules: Rules {
            held_until: Some(view::Time::server(from + 1.0)),
            ghost_players: true,
            private: true,
            leave: Some("Stop dashing".into()),
        },
        cues: vec![Cue {
            at: view::Time::server(from + 1.0),
            sound: Sound::Go,
        }],
        central: vec![Row::button(9, "Dash again")],
    };
    all[0].insert_resource(MadeUp(Some(view.clone())));
    run(&mut all, 10);
    assert_eq!(connection(all[1]).view.as_ref(), Some(&view));
    // Its rules: held, the others ghosts, the markers hidden.
    assert!(all[1].world().resource::<crate::car::Held>().0);
    assert!(all[1].world().resource::<GhostPlayers>().0);
    assert!(connection(all[1]).in_private_round());
    // Its gate in the world, its point on the map.
    let gates = |app: &mut App| {
        (app.world_mut().query_filtered::<(), With<Banner>>())
            .iter(app.world())
            .count()
    };
    assert_eq!(gates(all[1]), 1);
    let marks = all[1].world().resource::<crate::map::MapMarks>();
    assert_eq!(marks.0.get("event").map(Vec::len), Some(1));
    // The minimap points where its bar's arrow does.
    let pointed = |app: &App| {
        let targets = app.world().resource::<crate::map::MapTargets>();
        targets.0.values().flatten().copied().collect::<Vec<_>>()
    };
    let there = crate::map::MapTarget {
        at: Vec2::new(40.0, -30.0),
        color: [80, 255, 80],
    };
    assert_eq!(pointed(all[1]), [there]);
    // Its bar: the timer runs on here.
    let words = |app: &App| {
        let now = app.world().resource::<Time<Real>>().elapsed_secs_f64();
        words_now(connection(app), now, &view.hud[0])
    };
    let seconds = |words: &str| -> f64 {
        let clock = words.strip_prefix("Dashing ").expect(words);
        let (minutes, seconds) = clock.split_once(':').expect(words);
        minutes.parse::<f64>().unwrap() * 60.0 + seconds.parse::<f64>().unwrap()
    };
    let before = seconds(&words(all[1]));
    // Its menu drawn as the game draws it: Enter presses "Dash", told the server.
    let menu = view.menu.clone().unwrap();
    let ctx = egui::Context::default();
    crate::menu::style(&ctx);
    crate::menu::nav::hook(&ctx);
    let mut opened = crate::events::menus::Opened::default();
    let mut press = |keys: &[egui::Key]| {
        let mut input = egui::RawInput::default();
        for &key in keys {
            for pressed in [true, false] {
                input.events.push(egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                });
            }
        }
        let mut done = None;
        let _ = ctx.run_ui(input, |root| {
            done = Some(crate::events::menus::show(root.ctx(), &menu, &mut opened));
        });
        done.unwrap()
    };
    press(&[]);
    press(&[]);
    let done = press(&[egui::Key::Enter]);
    assert_eq!(done.acts, [(2, Act::Press)]);
    for (row, act) in done.acts {
        all[1]
            .world_mut()
            .resource_mut::<Connection>()
            .menu_act(menu.id, menu.rev, row, act);
    }
    run(&mut all, 60);
    let you = joined(all[1]).unwrap();
    let got = &all[0].world().resource::<Got>().0;
    assert_eq!(got.len(), 1);
    assert_eq!((got[0].0, got[0].1.menu, got[0].1.row), (you, 7, 2));
    assert_eq!(got[0].1.act, Act::Press);
    // A second on: the timer a second further, no longer held, "Go!" played.
    let after = seconds(&words(all[1]));
    assert!((after - before - 1.0).abs() < 0.15, "{before} → {after}");
    assert!(!all[1].world().resource::<crate::car::Held>().0);
    let effects = all[1].world().resource::<crate::audio::effects::Effects>();
    assert_eq!(effects.calls(), 1);
    // Out of it: everything of it gone.
    all[0].insert_resource(MadeUp(None));
    run(&mut all, 10);
    assert_eq!(connection(all[1]).view, None);
    assert_eq!(gates(all[1]), 0);
    assert!(!all[1].world().resource::<GhostPlayers>().0);
    assert!(!connection(all[1]).in_private_round());
    let marks = all[1].world().resource::<crate::map::MapMarks>();
    assert!(marks.0.get("event").is_none_or(Vec::is_empty));
    assert!(pointed(all[1]).is_empty());
}
