# Notes: Helicopters

Part of the repo's notes for Claude Code (conventions in `/repo/CLAUDE.md`). Loaded when working in `src/heli/`; keep it up to date.
Screenshot recipes (cars, parts, shops, races, heists, the rescue): the `screenshots` skill's `recipes.md`.

## Helicopters

`src/heli/`: `mod.rs` (`HeliPlugin` in `CorePlugin`; `Heli { cable, load }` +
`Transform` is one on screen; `Flown` ones (another player's rescue, the hunt's) are
dead reckoned from their latest `HeliPose`; never fogged, drawn at 900 m shrunk to look
as big when farther, beacons at least ~0.004 rad across, so the hunt's is seen from
anywhere; `Chase`, the hunt's flight) and `rescue.rs`.

- **Rescue** (R with `ResetRule::Road`, also a hunter's in a hunt): flies in from 140 m
  ahead of the car (where the chase camera looks), holds over the roof on a 12 m cable
  (longer to stay 4 m over trees and houses within 8 m: their `Upright::top`), lifts the
  car upright, carries it at ~10 m/s average over a lift clearing land, trees and houses,
  sets it down at the drive spot (see "Beginner help"), unhooks (`Car::place`), flies off
  8 s. ~10 s near a road (`the_helicopter_takes_the_car_to_the_road`). Neutral and
  parking brake on from the call, also once set down. Lets go if the driver's away or the
  car is moved by something else: more than `LET_GO` plus what its speed takes it in a
  step (a fixed 2 m dropped fast-carried cars; a long carry at the 30 s cap peaks near
  300 m/s).
- **The server's alone** (user's decision: a lean client; a later transport or reset to
  the garage needs no client change). R is only `DriverInput::reset` (a press in an input
  that came too late for its step is pressed in the next, `Shadow::late`, or a second R
  gets lost at a few frames a second). `Shadow` holds the `Rescue`, calls it by its
  `ResetRule` (`Round::reset_rule`, `Shadow::rule`; `Rescue::press`), drives the car as
  nobody's at the wheel while it has it, runs `rescue::fly` after the collisions
  (`Shadow::finish_step`) and ignores even a dev `Put` meanwhile.
  - While it has the car (`Shadow::taken`), `Yours::notice` carries the text for the
    player, and the server sends the player their own car like anyone's (`Cars`, no tag;
    our number in `Welcome::car`). The client (`car::Spectating` holds the notice) puts
    `car::ServerDriven` on the active car: not driven, simulated, predicted, checked or
    force-fed, hidden, engine hushed, body and `Transform` following the remote car of
    our number (`client::spectate`), drawn and heard like any other (helicopter from
    `CarState::heli`). `spectate` runs in `car::Placed`, and the camera after it: run
    before, it followed the car where it was the frame before on some frames (as the
    executor had it), and the carried car seemed to be in two places a frame's travel
    apart (`a_carried_car_is_drawn_in_one_place_with_the_camera_on_it`, at 60, 144 and
    45 Hz).
  - HUD notice (`hud::server_notice`, first line large): only the border's colour
    pulses, not its width (that resized the frame and wrapped the last letter); lines
    never wrap.
  - **Scripted cars**: while the server has a car its states carry
    `CarState::scripted`, and every game shows it `SCRIPTED_DELAY` (0.1 s) behind, on a
    cubic between the states around that time (`client::interpolate`; `KEPT` 12 states),
    carried on at most `SCRIPTED_AHEAD` past the latest, instead of dead reckoning (which
    overshot as the helicopter sped up and set down). Its helicopter is drawn at the same
    time between its poses (`RemoteCar::heli_at`, `fly_flown`) so the cable stays on the
    roof. Generic, for later transports; the hunt's helicopter (not a car) is still dead
    reckoned (`a_scripted_car_is_shown_on_its_way_between_its_states`).
  - Set down, the server gives it back as a move (`Yours::moved`, notice none) and the
    client predicts again
    (`the_server_rescues_a_players_car_while_their_game_looks_on`).
  - The menu's reset row is enabled whenever we're driving: whether R does anything is
    the server's call. No helicopter sound.
- **Heist escort** (see "Heists"): `Rescue::escort` starts where the escort hovered over
  the escape point, from a standstill (no `COMES_AT`; turns towards the car only from
  over `TURN_TOWARDS` away), holds on when nobody's at the wheel
  (`Rescue::driver_away` lets go of rescues only), notice "Got away!"
  (`shadow::ESCORTED`).
- **Hunt helicopter**: the server flies a `Chase` per running round in `run_rounds` over
  the hunted (50 m up, at least 30 m over the ground; no top speed, acceleration
  ≤ 7 m/s², so it lags, overshoots a hard stop and turns back; wanders ±6 m over a slow
  target) and sends `ToClient::Heli` 15/s to everyone in the round wherever they are
  (`Connection::hunt_heli`; drawn only in a running round). A hot heist's **police
  helicopter** (heat 4 on) is a `Chase` over the robber, sent as `ToClient::PoliceHeli`
  (`Connection::police_heli`), drawn white/blue (`Heli::police`; `follow_the_hunt` keeps
  one of each `Overhead` kind).
