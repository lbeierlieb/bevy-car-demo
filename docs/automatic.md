# Plan: an automatic gearbox (the Harlow's 10-speed)

The first real automatic gearbox: a torque converter and a planetary 10-speed, driven by
P, R, N, D and S. Built as a gearbox part like the manual ones, a trim option on both
Harlows, and sold as a replacement at car workshops.

## The user's wishes

- Positions P, R, N, D, S, moved through with the shift up/down controls.
- D is relaxed: even at full throttle it shifts up early.
- S keeps lower gears and shifts down when more load is asked for (pressing the gas
  further). That would be tiresome with keys (only full throttle), so keyboard drivers use D.
- A trim option for both Harlows (2.3T and 5.0).
- Car workshops sell it as a replacement.

## Assumptions (confirmed by the user where marked)

1. **The gearbox**: "10-speed automatic (inline, H/D pattern)"
   (`gearbox.10-speed-automatic-h-d-pattern`). The ratios are the real 10-speed's:
   4.70, 2.99, 2.15, 1.80, 1.52, 1.28, 1.00, 0.85, 0.69, 0.64, reverse 4.87. It weighs
   95 kg with its fluid (the six-speed weighs 55) and takes 800 N·m. It has the same
   inline H/D bellhousing as the six-speed, so it fits wherever that does, including a
   Merrow with a D or H.
2. **The automatic trims**: `harlow.2-3t-auto` and `harlow.5-0-auto`, named
   "… Automatic", each with a 3.15 final drive (the automatic's taller axle, as on the
   real car). Nothing else changes; mass is the manual's plus 40 kg.
3. **The torque converter**: a fluid coupling with torque multiplication.
   - Engine-side load follows (engine rpm / K)², with K set by the stall speed: about
     2600 rpm for the V8 at full throttle with the brake held, about 2400 for the 2.3T.
     The turbine's torque multiplication falls from about 2.0 at stall to 1.0 at the
     coupling point (speed ratio about 0.87).
   - A lock-up clutch closes from 3rd gear upwards at light and steady load (in D from
     about 45 km/h, in S from 4th) and opens for kickdown and in the lowest gears.
   - The converter's state is the turbine speed, set by the wheels through the gear, so no
     new spinning mass. Any new state goes into `snapshot!`.
4. **Creep**: in D or R at idle, the car creeps (about 6–8 km/h on the flat) and the brake
   holds it, like a real automatic. The idle control must keep the engine from stalling
   under the converter's load. An automatic never stalls from driving.
5. **Shifts**: clutch-to-clutch, with no gap in the drive.
   - An upshift takes 0.25 s: the ratio blends over that time and the ECU cuts some torque
     (ignition retard) so it doesn't jerk.
   - A downshift blips the engine up to the new gear's speed. Gears may be skipped
     (10 → 6 on kickdown).
   - No grinding, no clutch pedal (the pedal is ignored), no clutch wear. The gears still
     wear above their torque rating, as today.
6. **The positions and the controls**:
   - Shift down moves the lever back, P → R → N → D → S; shift up moves it forward,
     S → D → N → R → P (like pulling a console lever back) (user's decision).
   - P and R only go in below `REVERSE_SPEED` (2 m/s), and P locks the output shaft.
     Otherwise the press is refused, like reverse with a manual (the hint system can say
     so).
   - An H-shifter's gates do nothing with an automatic. Its sequential buttons, and the
     wheel's paddles bound to shift up/down, move the lever.
   - The starter only works in P or N (neutral safety switch). The hint says "Put it in
     P or N to start".
   - An automatic is in N by default (user's decision): a new or bought car, and after
     the game's teleports (rescue R, a round starting or ending, joining), with the
     parking brake on, like a manual today. One shift down then gets D.
7. **Shift logic, D (relaxed)**: shifts up by speed and throttle, early everywhere.
   - About 1500 rpm when cruising and at most about 3500 rpm at full throttle (the V8's
     redline is 7500), so even full throttle on keys feels calm.
   - Kickdown only when the pedal goes past about 90 %, and only as far as keeps the
     engine under D's full-throttle line.
   - It goes into top gear as soon as it can when cruising, and locks up early.
8. **Shift logic, S (sport)**: holds lower gears.
   - Shifts up near the redline at high throttle; at light throttle about 2500 rpm.
   - Shifts down when more load is asked for: the pedal pressed further quickly (by the
     pedal's rate as well as its position), into the gear where the engine has the most
     power for the speed.
   - Holds the gear when lifting (no shift up on lift for about 3 s), and shifts down
     under braking for engine braking, blipping.
   - With keys (only 0 and 100 %) S just runs every gear to near the redline, which is
     fine: D is for keys.
9. **The HUD's gear readout**: P, R, N, D4, S3 (position and gear).
10. **Network**: shifts already travel in each step's input (the shift count); the
    selector position is the server's (state on the drivetrain, in the snapshot). The
    gearbox's new fields go into the catalogue's wire format (`catalogue/wire.rs`), so
    `PROTOCOL` is bumped.
11. **The test drivers and AI**: `Drivetrain::automatic` (the robot clutch on a manual)
    stays as it is for manual gearboxes. With a real automatic the AI and the test
    drivers select D.
12. **Audio**: the engine follows its rpm as now. The converter's slip makes the revs
    flare when pulling away and on kickdown, which is heard for free. No new sounds.
13. **Shops**: the car workshops sell the automatic, as they do the six-speed today.
    Fitting it to a manual car just swaps the gearbox; the car then has no use for the
    clutch pedal. The showroom's trim row lists the automatic trims. Half the traffic
    Harlows are automatics (user's decision).

## Steps

1. **Catalogue**: `Gearbox` gets an `automatic: Option<Automatic>` (stall speed, the
   converter's curves, lock-up capacity, shift time); the 10-speed; the two trims; shop
   lines in `assets/shops.cfg` and `assets/dresden/shops.cfg` (car workshops). Saved cars
   and the stock cars don't change (the fixtures' fingerprint), except for the new trims.
2. **Physics**: the converter and lock-up in `physics/drivetrain.rs` (engine ↔ turbine),
   the powershift, P's lock, creep, no stalling from driving, the neutral safety switch.
   Everything new goes into `snapshot!`; replays stay identical to the bit.
3. **Selector and shift logic**: P/R/N/D/S on shift up/down, the refusals, D's and S's
   maps, kickdown, lift hold, braking downshifts, the blip.
4. **Game**: the HUD readout, hints (P/N to start; P or R refused while rolling), the
   teleports putting it in N, AI and test drivers selecting D.
5. **Tests**:
   - Stall speed with the brake held, and creep speed.
   - 0–100 km/h in D and in S for both trims against the manual. The real automatic V8
     is a little quicker than the manual; within 0.5 s either way is fine.
   - D at full throttle never above about 3500 rpm, S near the redline.
   - S shifts down when the pedal is pressed further at 60 km/h; D doesn't at 60 %.
   - P holds the car on a 15 % slope and is refused at speed; R is refused while
     rolling forward; the starter is refused in D.
   - No hunting: a constant speed and throttle make no back-and-forth shifts.
   - A Harlow automatic drifts in S (holds second).
   - Replays bit-identical; fixtures unchanged.
6. **Notes**: "Drivetrains made of parts", "The Harlow", "Engine model"; numbers in the
   references; the backlog item for the player's automatic removed; this plan deleted.

## Not in this plan (backlog)

- A manual mode in S (gears held by the paddles).
- High-stall converters as a tuning part (nice for drifting).
- Transmission temperature.
- Launch control and line lock.
- Automatics for other cars.
