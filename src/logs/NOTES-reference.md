# Reference: ECU logs

Reference for `src/logs/CLAUDE.md` ("ECU logs"): the tests.

## Tests

- `logs::tests`: packing (`values_pack_into_two_bytes_and_back`), a log's bytes
  (`a_log_reads_back`), the wire (`infos_and_asks_read_back`), a pull in first and
  second read back sample by sample (`a_log_of_a_pull_reads_what_the_car_did`),
  `a_stock_ecu_cant_log`, `ten_minutes_stop_a_log`, `recording_doesnt_change_a_replay`.
- `logs::graph::tests::the_view_zooms_around_the_cursor_and_follows_it`.
- `db::tests::logs_are_kept_with_their_samples` (also on the other dialects, ignored).
- `net::tests::logs`: `the_server_records_a_log_of_a_programmable_ecu` (refused on the stock
  ECU, two seconds are 41 samples, a change of ECU stops it),
  `a_guest_saves_logs_fetches_and_deletes_them` (a dyno log sent up in pieces, 20 at
  most, a deleted one gone), `an_accounts_logs_are_kept_between_sessions`.
