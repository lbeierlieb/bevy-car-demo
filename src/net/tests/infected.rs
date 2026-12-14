//! Infected.

use super::*;
use crate::events::view::Rgba;

/// The events with Infected at the origin, fenced in to a square, with road spots of its
/// own (the test's flat map has no roads to find them on).
fn infected_events() -> Vec<crate::events::Event> {
    let mut events = crate::events::parse(
        "infected 0 0 0 Tag\n  area -100 -100\n  area 100 -100\n  area 100 100\n  area -100 100",
    )
    .unwrap();
    let area = events[0].area.as_mut().unwrap();
    area.spots = vec![
        (Vec2::new(0.0, 0.0), 0.0),
        (Vec2::new(12.0, 0.0), 0.0),
        (Vec2::new(-40.0, 30.0), 0.0),
    ];
    events
}

/// The colour of the name tag over the other car a player sees.
fn tag_color(app: &mut App) -> crate::events::view::Rgba {
    let mut tags = app.world_mut().query::<&crate::net::client::Tag>();
    let tags: Vec<_> = tags.iter(app.world()).map(|tag| tag.0.color).collect();
    assert_eq!(tags.len(), 1, "one other car");
    tags[0]
}

/// The tints a player's game shows: its own car's, and the other car's.
fn tints(app: &mut App) -> (Option<Rgba>, Option<Rgba>) {
    use crate::looks::Tint;
    let mut ours = app
        .world_mut()
        .query_filtered::<Option<&Tint>, With<crate::car::Car>>();
    let ours: Vec<_> = ours.iter(app.world()).map(|t| t.map(|t| t.0)).collect();
    let mut others = app
        .world_mut()
        .query_filtered::<Option<&Tint>, With<RemoteCar>>();
    let others: Vec<_> = others.iter(app.world()).map(|t| t.map(|t| t.0)).collect();
    assert_eq!((ours.len(), others.len()), (1, 1), "our car and one other");
    (ours[0], others[0])
}

/// How many stings a player's game played.
fn stung(app: &App) -> u32 {
    app.world()
        .resource::<crate::audio::effects::Effects>()
        .stung()
}

/// A round of Infected: two players in the lobby, the start inside the area, the fence
/// solid on the server, a car out of the area put back in, R to a road inside; after the
/// spread time one infected at random (their name tags coloured, their car tinted in
/// every game, a sting heard in both), and touching the other infects them: everyone infected, it's over (no
/// tints left). Then again, and the infected one
/// leaving: the clean one won.
#[test]
fn infected_spreads_by_touch() {
    use crate::car::ResetRule;
    use crate::events::infected::{CLEAN_COLOR, Ending, INFECTED_COLOR, INFECTED_TINT, Settings};
    use crate::events::round::{Action, Game, Outcome, Phase};
    use crate::events::view::Rgba;
    let listener = LoopbackListener::default();
    let mut server = server(&listener);
    (server.world_mut().resource_mut::<Server>()).set_events(infected_events());
    let mut anna = player(&listener, "Anna", 0.0);
    let mut ben = player(&listener, "Ben", 6.0);
    // Their stings counted, heard from a camera by the area's middle.
    for app in [&mut anna, &mut ben] {
        app.insert_resource(crate::audio::effects::Effects::unheard())
            .init_resource::<crate::audio::SoundSettings>()
            .add_systems(PostUpdate, crate::audio::sting::cue);
        app.world_mut()
            .spawn((Camera3d::default(), GlobalTransform::default()));
    }
    let mut all = [&mut server, &mut anna, &mut ben];
    run(&mut all, 20);
    let id = |app: &App| match connection(app).status {
        Status::Joined { you } => you,
        _ => panic!("not joined"),
    };
    let (anna_id, ben_id) = (id(all[1]), id(all[2]));
    act(all[1], Action::Enter(0));
    run(&mut all, 5);
    act(all[2], Action::Enter(0));
    run(&mut all, 5);
    let lobby = round(all[2]).expect("Ben is in the lobby");
    assert_eq!(lobby.players, [anna_id, ben_id]);
    assert!(row(all[2], "Start").is_none(), "only the host starts");
    let settings = Settings {
        spread: 10,
        traffic: false,
        ..Settings::default()
    };
    act(all[1], Action::Game(Game::Infected(settings)));
    run(&mut all, 5);
    assert_eq!(round(all[2]).unwrap().game, Game::Infected(settings));
    press(all[1], "Start");
    run(&mut all, 30);
    assert!(round(all[1]).unwrap().running());
    for i in [1, 2] {
        all[i].world_mut().resource_mut::<WantsGhost>().0 = false;
    }
    // Nobody infected yet: white tags, no tints, the fence in the world and on the
    // server.
    assert_eq!(tag_color(all[1]), Rgba::WHITE);
    assert_eq!(tints(all[1]), (None, None));
    assert_eq!((stung(all[1]), stung(all[2])), (0, 0));
    let view = connection(all[1]).view.clone().unwrap();
    assert!(view.rules.private && view.rules.held_until.is_none());
    let fence = infected_events()[0].area.as_ref().unwrap().fence.len();
    assert_eq!(view.objects.len(), fence);
    {
        let mut peers = all[0].world_mut().query::<&server::Peer>();
        assert!(
            peers
                .iter(all[0].world())
                .all(|p| p.shadow.barriers.is_some()),
            "the fence is solid on the server"
        );
    }
    // R goes to the road spot inside nearest the car.
    assert!(matches!(rule(all[0], all[1]), ResetRule::Spot(..)));
    // A car over the fence is put back inside.
    teleport(all[2], move |car| {
        car.body.position = Vec3::new(150.0, 0.5, 0.0)
    });
    run(&mut all, 20);
    let at = car(all[2]).body.position.xz();
    assert!(
        at.x.abs() < 100.0 && at.y.abs() < 100.0,
        "back inside: {at}"
    );
    // Apart for the spread time; then one of them is infected.
    teleport(all[2], move |car| {
        car.body.position = Vec3::new(-40.0, 0.5, 30.0);
        car.body.velocity = Vec3::ZERO;
    });
    run(&mut all, 60 * 10);
    let spread = round(all[1]).unwrap();
    let Phase::Running {
        play: crate::events::round::Play::Infected(spread),
        ..
    } = spread.phase
    else {
        panic!("{:?}", spread.phase);
    };
    assert_eq!(spread.infections.len(), 1, "{spread:?}");
    let first = spread.infections[0].whom;
    let (sick, well) = if first == anna_id { (1, 2) } else { (2, 1) };
    run(&mut all, 10);
    assert_eq!(tag_color(all[well]), INFECTED_COLOR);
    assert_eq!(tag_color(all[sick]), CLEAN_COLOR);
    let sick_tint = Some(INFECTED_TINT);
    assert_eq!(tints(all[sick]), (sick_tint, None));
    assert_eq!(tints(all[well]), (None, sick_tint));
    // The infected hears it in their car, the other from theirs 50 m off.
    assert_eq!((stung(all[1]), stung(all[2])), (1, 1));
    // The infected car into the clean one: everyone infected, it's over.
    let at = car(all[well]).body.position;
    teleport(all[sick], move |car| car.body.position = at + Vec3::X * 1.5);
    run(&mut all, 20);
    let after = round(all[1]).unwrap();
    let Phase::Lobby {
        last: Some(Outcome::Infected(outcome)),
    } = &after.phase
    else {
        panic!("still {:?}", after.phase);
    };
    assert_eq!(outcome.ending, Ending::AllInfected);
    let names = ["", "Anna", "Ben"];
    assert_eq!(
        outcome
            .last
            .as_ref()
            .map(|(whom, by, _)| (whom.as_str(), by.as_str())),
        Some((names[well], names[sick]))
    );
    assert_eq!(after.players.len(), 2, "both in the lobby");
    for i in [1, 2] {
        assert_eq!(tints(all[i]), (None, None));
    }
    // Again; once one is infected, they leave: the clean one won.
    run(&mut all, 30);
    act(all[1], Action::Start);
    run(&mut all, 60 * 10 + 20);
    let spread = round(all[1]).unwrap().spread().cloned().expect("running");
    let first = spread.infections[0].whom;
    let leaving = if first == anna_id { 1 } else { 2 };
    act(all[leaving], Action::Leave);
    run(&mut all, 10);
    let stays = 3 - leaving;
    let after = round(all[stays]).unwrap();
    let Phase::Lobby {
        last: Some(Outcome::Infected(outcome)),
    } = &after.phase
    else {
        panic!("still {:?}", after.phase);
    };
    assert_eq!(outcome.ending, Ending::InfectedLeft);
    assert_eq!(outcome.clean, [names[stays]]);
}
