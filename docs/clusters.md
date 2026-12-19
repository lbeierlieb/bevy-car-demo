# Plan: instrument clusters as parts

User's decisions: the cockpit's cluster is a catalogue part (owned, fitted, swapped; the
server fits it); one standard size and mounting, so any cluster fits any car; it reads
standard signals (rpm, speed, the indicators) whatever the engine or ECU; it shows only
the rev counter, the speedometer and the indicator arrows; its scales are its own (the
factory one matches the trim: speedo to the next round number above the trim's top
speed, rev scale about 1000 rpm above the factory redline, red band from the redline);
an engine swap keeps it (a stale red band, the needle pegged at the stop); a look per
car, trims with other scales other parts of it; the Corwin an old-school design of its
own, every other car a plain standard one; km/h only; the HUD stays neutral; saved cars
get their trim's factory cluster. Later, not now: a programmable digital cluster.

## Choices (Claude's)

- `Kind::Cluster`, `Does::Cluster(Cluster)`: `Cluster` (`src/cluster.rs`, shared with the
  game) has the speedo's top (km/h), the rev scale's top and the red band's start (rpm)
  and its `Look`, an enum with one kind now (`Look::Dials`, round dials) so a digital one
  is another variant later. The look is data on the wire: dials' radius and spread,
  sweep, which side the speedo is, tick and numeral steps, colours, needle, arrows.
- A required slot "Instrument cluster" on every shell (the Skerry's too), no mount: any
  cluster fits. Car workshops fit it (the slot's default trades) and sell every cluster
  (`cluster.*`); tuning shops none for now. Price 0 as every part; trade value a guess.
  Weighs nothing to the physics (in the dashboard's mass, as the bushings' in the arms),
  so no factory car changes by a bit.
- Designs next to the trims (`catalogue/chassis.rs`): `chassis::Car::cluster` (a design:
  slug, name, look); the standard one for every car but the Corwin. Each trim names its
  speedo's top (`TrimSpec::speedo`, the first 20 km/h at or above its top speed; a test
  measures every trim's top speed and holds it); the rev scale and the red band follow
  from the factory engine's redline. Parts of a design with the same scales are one
  part (`cluster.<design>.<speedo>-<revs>-<red>`).
- Saved cars: the empty required slot is filled with the factory cluster of the
  chassis' trim nearest the car (its engine version first, then the most parts alike).
- The standard slot (`cockpit::SLOT`): a rectangle facing the driver ahead of the
  wheel, where today's gauges are; every cluster draws inside it (its own panel, dials,
  arrows). The game's dashboard (one for every car, `cockpit.rs`; the body models have
  no interior) has a hood over the slot. The Corwin's model isn't touched.
- Drawing: built once when the cluster is fitted (and again when it changes: the car
  isn't respawned for a part that isn't in `CarBuild`); needles move by transform
  (`set_if_neq`), the lit arrows by visibility; numerals are meshes of a small stroke
  font (no bevy text, and egui's painting over the scene would show through the
  steering wheel).

## Steps

1. Data, wire, catalogue, trims, shops, saving, fitting tests (one commit).
2. Drawing in the cockpit (one commit), screenshots.
3. Notes, backlog, this plan deleted.
