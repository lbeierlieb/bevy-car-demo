# Reference: ECU logs

Reference for `src/logs/CLAUDE.md` ("ECU logs"): the tests and the implied injectors.

## Tests

- `logs::tests`: packing (`values_pack_into_two_bytes_and_back`), a log's bytes
  (`a_log_reads_back`), the wire (`infos_and_asks_read_back`), a pull in first and
  second read back sample by sample (`a_log_of_a_pull_reads_what_the_car_did`),
  `a_stock_ecu_cant_log`, `ten_minutes_stop_a_log`, `recording_doesnt_change_a_replay`;
  ignored printer `implied_injectors` (every factory version's injector and the most duty
  it reads flat out, and the B16 turbocharged on a programmable ECU).
- `logs::graph::tests::the_view_zooms_around_the_cursor_and_follows_it`.
- `db::tests::logs_are_kept_with_their_samples` (also on the other dialects, ignored).
- `net::tests`: `the_server_records_a_log_of_a_programmable_ecu` (refused on the stock
  ECU, two seconds are 41 samples, a change of ECU stops it),
  `a_guest_saves_logs_fetches_and_deletes_them` (a dyno log sent up in pieces, 20 at
  most, a deleted one gone), `an_accounts_logs_are_kept_between_sessions`.

## Implied injectors (`implied_injectors`)

Sized for 80 % duty flat out where the factory engine burns the most fuel, 0.9 ms dead
time (cc/min of petrol at 0.74 kg/l):

| Engine | cc/min | g/s |
|---|---|---|
| B16 | 138 | 1.70 |
| B20 | 166 | 2.05 |
| B16R | 261 | 3.22 |
| R80 | 284 | 3.50 |
| K20 | 242 | 2.99 |
| K20R | 311 | 3.83 |
| K24 | 259 | 3.20 |
| D23T | 625 | 7.70 |
| H50 | 345 | 4.26 |
| F47 | 157 | 1.94 |

Each takes 2–6 ms to work out (once per version and process). The B16 turbocharged
(low compression pistons, the medium turbo) on a programmable ECU's factory tune reads
132 % flat out on the B16's injectors (shown red; it still runs as tuned).

