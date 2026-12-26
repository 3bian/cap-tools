;; Copyright 3bian Limited and Contributors.
;; SPDX-License-Identifier: MIT

(relation test_covers [package sym, kind sym, item str, covered u64, test str])
(facts test_covers
  [cap-riscv code "S001" 1 "machine.rs::a_program_outside_ram_is_refused"]
  [cap-riscv code "S002" 1 "bridge.rs::i2c_targets_come_from_the_channel"]
  [cap-riscv code "S003" 1 "protocol.rs::malformed_lines_are_refused"]
  [cap-riscv code "S004" 1 "machine.rs::simulator_error_codes_match_register"])
