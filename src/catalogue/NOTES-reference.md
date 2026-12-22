# Reference: catalogue, owned cars and parts

Reference for the notes in `src/catalogue/CLAUDE.md`; read the section a task needs.
The cars' and engines' specs are the files' (`catalogue/`), and what they must make is in the
tests that hold them; the ignored printers below measure them afresh.

## Tests per area

Tests are found by name. The ignored printers of cars and engines (curves, manifolds,
turbos, superchargers, shafts, the cars' numbers) are listed in
`src/physics/NOTES-reference.md`, "Measuring tools"; these ignored ones are only here
(run with `-- --ignored --nocapture`):

- `a_supercharged_k20r_by_compression` (`sim/blown.rs`: for choosing the factory
  supercharged version's compression), `shaft_torques_of_a_power_build` (for setting
  the shafts' files).
- The database's other dialects: `on_another_database` with
  `CAR_SIM_TEST_DB=postgres://…` or `mysql://…` (a server started by hand from nixpkgs
  in the scratchpad); every other test uses `sqlite::memory:`.
- `write_saved_cars`: see the fixtures in the notes' "Items".

## Server binary and NixOS options for accounts

`--database URL`, `--database-file F`, `--guests on|off` (off; needs a database),
`server --database URL user add|password|remove NAME | list` (the password from the
terminal, else a line of stdin). NixOS (`nix/module.nix`): `database` (SQLite under
`/var/lib/car-sim` by default), `databaseFile` (a credential), `guests`, and the command
`car-sim-user`.

## Trading (`trade.rs`, `net/trading.rs`, `dealers.rs`)

- **The wallet in memory is a lower bound.** With an account, `Peer::pay` sends
  `Job::Pay` (`Store::pay`: the money, never below 0, and the belongings in one
  transaction). The lock refresh also reads wallets (`Answer::Balances`), taken only if
  the server didn't change that wallet since asking (`money_changes`,
  `Server::asked_money`). Guests and servers without a database have the start amount
  for the session.
- **Marketplace**: every step is one transaction in `db.rs` (`Store::offer` saves the
  offer with the seller's belongings; `buy_offer` needs the offer still there at that
  price, and `DELETE`'s row count decides between two buyers). While an answer is
  awaited, `Peer::market_waiting` stops `save_all` overwriting what the database did
  meanwhile, and a player leaving waits (`flush`).
- Used parts shops and used car dealers make up their stock from the `sells` lines,
  seeded by shop name, period (`STOCK_PERIOD`) and a per-server number
  (`net::trading::Stocks`); prices are `trade.rs`'s.
- A dealer's window asks `Look` again until something came.

## Superchargers

`physics/engine/supercharger.rs`; `Effect::Supercharger` with a `SuperchargerKit`.
- **The catalogue's centrifugal one** (the K20S's) **has one size** (`SuperchargerKit::size`): the
  same impeller and gearing on any engine, so the same tip speed, and the less boost the
  bigger the engine is for it.
- **A kit without a `size`** (the tests' centrifugal one and Roots blower) **is for a 2-litre
  engine and is scaled to the engine** (`SuperchargerKit::fit`):
  a Roots blower's displacement and leak go with the engine's size, a centrifugal one's
  impeller with its root and the gearing with one over that, so the tip speed and about
  the same boost come out on any engine. Never the same gearing for every size: a big
  V8 then gets several times the boost and holes its pistons in a second.
- A kit comes without an intercooler; an intercooler with nothing to cool is dropped in
  `Parts::hardware`. One intercooler serves a turbo or a supercharger
  (`EngineHardware::intercooler`).
- Nothing of it is in the maps' fingerprint (no bake): the blower, its intercooler, a
  vented diverter valve. `Ecu::calibrated` reaches higher pressures with any forced
  induction fitted. `Engine::torque` takes the drive torque off (`blower_torque`).

## The body in pieces (`body.rs`, `mechanicals.rs`)

- `items::dress` makes the `Dress` from the tree: the first of a pair of slots is the
  left one. `Looks::car` is the tree, so other players' cars are drawn the same way;
  `visuals` caches each body with its mechanicals by `Dress::key` and `mechanicals::key`.
- The model's pieces are hollow (inner faces in the bay's or the cabin's colours, glass
  single-sided), so a missing piece shows what's under it.
- **`mechanicals.rs` draws parts by what they do, never by name** (`mechanicals::Engine`:
  the tree resolved, compared with its block's own as an engine of its size usually is): sizes
  and colours follow the hardware's figures against the stock ones'.
- **The floor is open under the drive** (`mechanicals::openings`): the models have a flat one under
  everything, so its faces are cut away (`body::Holes`) under the engine and the gearbox, along a prop
  shaft (with a tunnel's sheet over it) and about a driven rear axle.
- Where the engine is drawn follows `items::powertrain` (an engine subframe's at the
  rear).

## Accounts and saving (`db.rs`, `net/accounts.rs`, `saved.rs`)

- **The instance lock** (table `active`): taken if it's ours, missing, or older than
  `STALE`, or by force for a local server's one player (`--alone`); refreshed every `REFRESH`; deleted on leaving.
- **What is saved when**: `Shadow::kept` (the own car while one is lent) every
  `SAVE_EVERY` and when the player leaves (a server stopped saves nothing more: a local
  server's scripts wait for the player to have left first, `local-server.sh`). The car driven is saved alone unless `Owned::revision` moved; then
  everything goes in one transaction (`save_belongings`).
- On `admit`, the saved car and its `Condition` are given to the server's car when it
  starts; an unreadable one gives the start car and is logged.
- The saved format is described in `saved.rs`'s header.
