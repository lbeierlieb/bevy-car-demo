//! Work done on a car whose new engine's maps still bake (`Shadow::pending`: it drives on as it
//! was): the car saved, parked and given back is the one worked on, as worn and as full as the one
//! driven, and no part is lost or there twice.

use super::bakes::{bakes_by_hand, finish_bake, rebore, with_engine_shop};
use super::*;
use crate::net::accounts::AccountId;
use crate::net::bakes::BakedMaps;
use crate::net::server::Peer;
use crate::owned::Owned;
use crate::saved::Condition;
use crate::spec::CarSpec;

type Bakes = Arc<Mutex<Vec<(EngineHardware, Baking)>>>;

/// Anna, logged in on a server whose bakes are finished by hand, her engine rebored with the maps
/// baking, driven on meanwhile: her tires more worn (`TREAD`) and `FUEL` litres left.
struct Reboring {
    listener: LoopbackListener,
    file: std::path::PathBuf,
    server: App,
    anna: App,
    bakes: Bakes,
}

const TREAD: f32 = 0.5;
const FUEL: f32 = 7.0;
/// How worn the head gasket is: in the engine, but no part of what's worked on.
const GASKET: f32 = 0.2;

impl Reboring {
    fn new() -> Self {
        let listener = LoopbackListener::default();
        let (file, mut server) = server_with_accounts(&listener, false);
        with_engine_shop(&mut server);
        let bakes = bakes_by_hand(&mut server);
        let mut anna = account_driver(&listener, "Anna", "secret");
        assert!(matches!(
            log_in(&mut server, &mut anna),
            Status::Joined { .. }
        ));
        teleport(&mut anna, |car| {
            car.corners[0].tread.wear[2] = 0.3;
            car.drivetrain.engine.damage.head_gasket = GASKET;
            car.drivetrain.engine.damage.cylinders[0].piston = 0.4;
        });
        run(&mut [&mut server, &mut anna], 30);
        rebore(&mut anna);
        run(&mut [&mut server, &mut anna], 10);
        let mut it = Self {
            listener,
            file,
            server,
            anna,
            bakes,
        };
        assert!(it.peer().shadow.pending(), "nothing to bake");
        teleport(&mut it.anna, |car| {
            car.corners[0].tread.wear[2] = TREAD;
            let tank = car.setup.tank.litres;
            car.refuel(FUEL / tank);
        });
        it.run(10);
        it
    }

    fn run(&mut self, frames: usize) {
        run(&mut [&mut self.server, &mut self.anna], frames);
    }

    fn peer(&mut self) -> Mut<'_, Peer> {
        let mut peers = self.server.world_mut().query::<&mut Peer>();
        peers.single_mut(self.server.world_mut()).unwrap()
    }

    /// Every bake asked for so far finished.
    fn finish_bakes(&mut self) {
        for bake in self.bakes.lock().unwrap().iter() {
            finish_bake(bake);
        }
    }

    /// What the database has of Anna's now.
    fn saved(&mut self, account: AccountId) -> (Option<(CarSpec, Condition)>, Owned) {
        let server = self.server.world().resource::<Server>();
        let flushed = (server.accounts.as_ref()).is_some_and(|a| a.flush(Duration::from_secs(30)));
        assert!(flushed);
        let url = format!("sqlite://{}", self.file.display());
        let belongings = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                let store = crate::db::Store::open(&url).await.unwrap();
                store.belongings(account).await.unwrap()
            });
        stash::read(&crate::catalogue::builtin(), &belongings, "Anna")
    }

    /// Leaves, and comes back with the maps baked.
    fn come_back(&mut self) {
        (self.anna.world_mut().resource_mut::<Connection>()).close();
        run(&mut [&mut self.server], 5);
        self.anna = account_driver(&self.listener, "Anna", "secret");
        assert!(matches!(
            log_in(&mut self.server, &mut self.anna),
            Status::Joined { .. }
        ));
        self.finish_bakes();
        self.run(60);
    }
}

impl Drop for Reboring {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.file);
    }
}

/// The car `spec` in `condition` is the one rebored, as worn and as full as it was driven last.
fn assert_rebored(spec: &CarSpec, condition: &Condition) {
    assert_eq!(spec.parts.bore, 3, "the work is lost");
    assert!((condition.fuel - FUEL).abs() < 0.2, "{} L", condition.fuel);
    let tread = condition.treads[0][2];
    assert!((tread - TREAD).abs() < 0.01, "the tire's wear: {tread}");
    let damage = &condition.damage;
    assert!((damage.head_gasket - GASKET).abs() < 0.01, "{damage:?}");
    assert!(damage.cylinders[0].piston < 0.01, "new pistons: {damage:?}");
}

/// The pistons taken out are there once, in the trunk or at the shop.
fn assert_old_pistons_once(spec: &CarSpec, owned: &Owned) {
    let catalogue = crate::catalogue::builtin();
    let held = owned.held.iter().flat_map(|(_, items)| items);
    let loose = spec.cargo.iter().chain(&owned.parts).chain(held);
    let pistons = loose
        .filter(|item| item.def(&catalogue).id.contains("pistons"))
        .count();
    assert_eq!(pistons, 1);
}

#[test]
fn a_player_who_leaves_while_the_maps_bake_keeps_the_work() {
    let mut it = Reboring::new();
    it.come_back();
    let peer = it.peer();
    let condition = Condition::of(peer.shadow.latest().expect("a car"));
    let spec = peer.shadow.driven().unwrap();
    assert_rebored(spec, &condition);
    assert_old_pistons_once(spec, &peer.owned);
    assert!(!peer.shadow.pending());
}

#[test]
fn a_save_while_the_maps_bake_has_the_work() {
    let mut it = Reboring::new();
    let account = it.peer().account.unwrap();
    // The regular saves: everything as something changed, then the car alone.
    for _ in 0..2 {
        it.run((server::SAVE_EVERY / FRAME) as usize + 10);
        let (car, owned) = it.saved(account);
        let (spec, mut condition) = car.expect("a car saved");
        assert!(condition.fuel <= FUEL + 0.01, "{} L", condition.fuel);
        // (Its engine ran meanwhile.)
        condition.fuel = condition.fuel.max(FUEL);
        assert_rebored(&spec, &condition);
        assert_old_pistons_once(&spec, &owned);
    }
}

#[test]
fn a_car_lent_while_the_maps_bake_leaves_the_work_to_the_own_car() {
    let mut it = Reboring::new();
    let spot = shadow::Spot {
        at: Vec2::ZERO,
        yaw: 0.0,
        parked: true,
        hold: 0.0,
        start: false,
    };
    let terrain = Terrain::flat();
    let lent = CarSpec::of(
        &CarSetup::of_trim(&crate::catalogue::builtin(), "merrow.r80").expect("a trim to lend"),
    );
    let world = it.server.world_mut();
    let told = world.resource_scope(|world, mut baked: Mut<BakedMaps>| {
        let mut peers = world.query::<&mut Peer>();
        let mut peer = peers.single_mut(world).unwrap();
        peer.shadow.lend(lent, &mut baked, &terrain, spot)
    });
    assert!(told.is_some(), "nothing lent");
    it.run(10);
    // The maps come while the lent car is driven: it stays the lent one.
    it.finish_bakes();
    it.run(10);
    assert_ne!(it.peer().shadow.driven().unwrap().parts.bore, 3);
    // (Leaving now, it would be saved with the work.)
    let belongings = stash::belongings(&it.peer(), &crate::catalogue::builtin());
    let (car, owned) = stash::read(&crate::catalogue::builtin(), &belongings, "Anna");
    let (spec, condition) = car.expect("her car");
    assert_rebored(&spec, &condition);
    assert_old_pistons_once(&spec, &owned);
    it.peer().shadow.give_back(&terrain, spot);
    it.run(60);
    let peer = it.peer();
    let condition = Condition::of(peer.shadow.latest().expect("a car"));
    let spec = peer.shadow.driven().unwrap();
    assert_rebored(spec, &condition);
    assert_old_pistons_once(spec, &peer.owned);
}

#[test]
fn another_car_bought_while_the_maps_bake_parks_the_one_worked_on() {
    let mut it = Reboring::new();
    let buy = protocol::ToServer::Buy {
        trim: 1,
        trade_in: false,
    };
    it.anna.world_mut().resource_mut::<Connection>().say(&buy);
    it.run(60);
    it.finish_bakes();
    it.run(60);
    let peer = it.peer();
    // The new car is as it came.
    let new = Condition::of(peer.shadow.latest().expect("the new car"));
    assert_ne!(peer.shadow.driven().unwrap().parts.bore, 3);
    assert!(new.fuel > 15.0 && new.treads[0][2] < 0.01, "{new:?}");
    let [parked] = &peer.owned.cars[..] else {
        panic!("{} cars parked", peer.owned.cars.len());
    };
    assert_rebored(&parked.spec, &parked.condition);
    assert_old_pistons_once(&parked.spec, &peer.owned);
}

/// A car taken out of the garage whose maps have to be baked first comes as it was parked: what
/// the one driving meanwhile wears and burns isn't its.
#[test]
fn a_car_from_the_garage_whose_maps_bake_comes_as_it_was_parked() {
    let mut it = Reboring::new();
    let buy = protocol::ToServer::Buy {
        trim: 1,
        trade_in: false,
    };
    it.anna.world_mut().resource_mut::<Connection>().say(&buy);
    it.run(60);
    let parked = it.peer().owned.cars.remove(0);
    let world = it.server.world_mut();
    world.resource_scope(|world, mut baked: Mut<BakedMaps>| {
        let mut peers = world.query::<&mut Peer>();
        let mut peer = peers.single_mut(world).unwrap();
        (peer.shadow).set_another(parked.spec, parked.condition, &mut baked);
        assert!(peer.shadow.pending());
    });
    teleport(&mut it.anna, |car| {
        car.refuel(1.0);
        car.corners[0].tread.wear[2] = 0.9;
        car.drivetrain.engine.damage.head_gasket = 0.9;
    });
    it.run(10);
    it.finish_bakes();
    it.run(60);
    let peer = it.peer();
    let condition = Condition::of(peer.shadow.latest().expect("a car"));
    assert_rebored(peer.shadow.driven().unwrap(), &condition);
}
